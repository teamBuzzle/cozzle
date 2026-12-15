//! Draws an SVG file nobody vouches for. The boundary is the renderer's own setup: it gets no way to
//! load anything but small pictures embedded in the file, so no path, share or address is ever
//! opened. The renderer trusts its input in other ways, so drawings that would unfold into too many
//! elements or too much memory are refused before they reach it.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use image::{Frame, ImageFormat, ImageReader, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{FontResolver, Group, ImageHrefResolver, ImageKind, Node, Options, Paint, Tree, fontdb, roxmltree};

use crate::media::Problem;

/// Text size from which a file no longer gets drawn.
const MAX_TEXT: usize = 50 * 1024 * 1024;
/// Elements after every reference is followed, with long values counted as more than one.
const MAX_ELEMENTS: u64 = 1_000_000;
const VALUE_PER_ELEMENT: usize = 512;
/// Elements inside elements, through references too.
const MAX_DEPTH: usize = 256;
/// The renderer calls itself once per level.
const STACK: usize = 64 * 1024 * 1024;
/// Pixels that layers, patterns and embedded pictures may take at once.
const MAX_PIXELS: f64 = 128. * 1024. * 1024.;
/// What written-out XML entities may add to the text.
const MAX_ENTITY: usize = 1024;
const MAX_ENTITY_TEXT: usize = 64 * 1024 * 1024;
/// A drawing is made this much larger than its own size, within these sides, so zooming stays sharp.
const OVERSAMPLE: f32 = 4.;
const SIDES: (f32, f32) = (1024., 4096.);

/// The drawing, blue first as the app's renderer takes it, and the size the file gives itself.
pub struct Drawing {
    pub frame: Frame,
    pub width: f32,
    pub height: f32,
}

pub fn draw(bytes: Vec<u8>) -> Result<Drawing, Problem> {
    // Its own thread, because background threads have small stacks.
    let work = std::thread::Builder::new().stack_size(STACK).spawn(move || draw_here(&bytes));
    let work = work.map_err(|e| Problem::Read(crate::workspace::io_reason(&e)))?;
    work.join().unwrap_or(Err(Problem::Corrupt))
}

fn draw_here(bytes: &[u8]) -> Result<Drawing, Problem> {
    if bytes.len() > MAX_TEXT {
        return Err(Problem::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Problem::Corrupt)?;
    if !has_small_entities(text) {
        return Err(Problem::TooLarge);
    }
    let options =
        roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: MAX_ELEMENTS as u32, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, options).map_err(|_| Problem::Corrupt)?;
    if Unfolded::count(&doc).is_none_or(|n| n > MAX_ELEMENTS) {
        return Err(Problem::TooLarge);
    }
    let tree = Tree::from_xmltree(&doc, &sealed_options()).map_err(|_| Problem::Corrupt)?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let longest = width.max(height);
    let mut scale = (longest * OVERSAMPLE).clamp(SIDES.0, SIDES.1) / longest;
    // Layers shrink with the drawing.
    let fits = |scale: f32| {
        let canvas = f64::from(width * scale) * f64::from(height * scale);
        let mut layers = Layers { left: MAX_ELEMENTS, canvas };
        layers.weigh(tree.root(), f64::from(scale)).map(|peak| peak + canvas <= MAX_PIXELS)
    };
    while !fits(scale).ok_or(Problem::TooLarge)? {
        scale /= 2.;
        if longest * scale < 64. {
            return Err(Problem::TooLarge);
        }
    }
    let side = |length: f32| (length * scale).round().max(1.) as u32;
    let mut pixmap = Pixmap::new(side(width), side(height)).ok_or(Problem::TooLarge)?;
    resvg::render(&tree, Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut image = RgbaImage::new(pixmap.width(), pixmap.height());
    for (to, from) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = from.demultiply();
        to.0 = [color.blue(), color.green(), color.red(), color.alpha()];
    }
    Ok(Drawing { frame: Frame::new(image), width: width.round(), height: height.round() })
}

/// Whether the document's entities stay small written out. The XML reader limits how deep they go,
/// not how much text they make.
fn has_small_entities(text: &str) -> bool {
    let mut longest = 0;
    for declared in text.split("<!ENTITY").skip(1) {
        let Some(start) = declared.find(['"', '\'']) else { return false };
        let quote = &declared[start..start + 1];
        let Some(value) = declared[start + 1..].split_once(quote).map(|(value, _)| value) else { return false };
        // Entities made of entities grow with every level; drawings do not need them.
        if value.len() > MAX_ENTITY || value.replace("&#", "").contains('&') {
            return false;
        }
        longest = longest.max(value.len());
    }
    text.matches('&').count().saturating_mul(longest) <= MAX_ENTITY_TEXT
}

/// How many elements a document has after every reference is followed. `<use>`, markers and masks
/// that refer to each other can make a short file endless.
struct Unfolded<'a, 'b> {
    by_id: HashMap<&'a str, Vec<roxmltree::Node<'a, 'b>>>,
    /// References in a style sheet can apply to any element.
    styled: Vec<&'a str>,
    /// None while the element is being counted.
    known: HashMap<roxmltree::NodeId, Option<u64>>,
}

impl<'a, 'b> Unfolded<'a, 'b> {
    /// None for a document that refers to itself or goes too deep.
    fn count(doc: &'a roxmltree::Document<'b>) -> Option<u64> {
        let mut by_id: HashMap<&str, Vec<_>> = HashMap::new();
        let mut styled = Vec::new();
        for node in doc.descendants().filter(|n| n.is_element()) {
            if let Some(id) = node.attribute("id") {
                by_id.entry(id).or_default().push(node);
            }
            if node.tag_name().name() == "style" {
                node.children().filter_map(|c| c.text()).for_each(|text| styled.extend(style_references(text)));
            }
        }
        Self { by_id, styled, known: HashMap::new() }.element(doc.root_element(), 0)
    }

    fn element(&mut self, node: roxmltree::Node<'a, 'b>, depth: usize) -> Option<u64> {
        if depth > MAX_DEPTH {
            return None;
        }
        if let Some(known) = self.known.get(&node.id()) {
            return *known;
        }
        self.known.insert(node.id(), None);
        let text = node.attributes().map(|a| a.value().len()).sum::<usize>() + node.text().map_or(0, str::len);
        let mut total = 1 + (text / VALUE_PER_ELEMENT) as u64;
        // A marker is drawn at every corner of its line.
        let corners = node.attribute("d").or(node.attribute("points")).map_or(1, |line| line.len() as u64 / 2 + 1);
        let mut references: Vec<(&str, bool)> = Vec::new();
        for attribute in node.attributes() {
            let (name, value) = (attribute.name(), attribute.value());
            if name == "href" {
                references.extend(value.trim().strip_prefix('#').map(|id| (id, false)));
            }
            let is_marker = name.starts_with("marker") || value.contains("marker");
            references.extend(style_references(value).map(|id| (id, is_marker)));
        }
        if !matches!(node.tag_name().name(), "style" | "defs" | "stop") {
            references.extend(self.styled.iter().map(|id| (*id, true)));
        }
        for (id, is_marker) in references {
            for target in self.by_id.get(id).cloned().unwrap_or_default() {
                // Gradients are small and shared.
                if !matches!(target.tag_name().name(), "linearGradient" | "radialGradient") {
                    let times = if is_marker { corners } else { 1 };
                    total = total.saturating_add(self.element(target, depth + 1)?.saturating_mul(times));
                }
            }
        }
        for child in node.children().filter(|c| c.is_element()) {
            total = total.saturating_add(self.element(child, depth + 1)?);
        }
        self.known.insert(node.id(), Some(total));
        Some(total)
    }
}

/// The ids in `url(#id)`.
fn style_references(text: &str) -> impl Iterator<Item = &str> {
    text.split("url(").skip(1).filter_map(|rest| {
        let id = rest.split(')').next()?.trim().trim_matches(['"', '\'']).trim();
        id.strip_prefix('#')
    })
}

/// Memory the renderer needs beside the canvas, in pixels.
struct Layers {
    /// Elements still allowed. Shared masks are drawn again at each use.
    left: u64,
    canvas: f64,
}

impl Layers {
    /// The most that is in use at one moment while drawing `group`, or None when it has too many parts.
    fn weigh(&mut self, group: &Group, scale: f64) -> Option<f64> {
        self.left = self.left.checked_sub(1)?;
        let mut own = 0.;
        if group.should_isolate() {
            let place = group.abs_layer_bounding_box();
            let area = (f64::from(place.width()) * scale + 4.) * (f64::from(place.height()) * scale + 4.);
            let steps: usize = group.filters().iter().map(|f| f.primitives().len() + 2).sum();
            // The renderer cuts layers to this many canvases; clips and masks need two more.
            own = area.min(self.canvas * 25.) * (steps + 3) as f64;
        }
        let mut inside: f64 = 0.;
        for node in group.children() {
            self.left = self.left.checked_sub(1)?;
            inside = inside.max(match node {
                Node::Group(group) => self.weigh(group, scale)?,
                Node::Text(text) => self.weigh(text.flattened(), scale)?,
                Node::Path(path) => {
                    let paints = [path.fill().map(|f| f.paint()), path.stroke().map(|s| s.paint())];
                    let mut most: f64 = 0.;
                    for paint in paints.into_iter().flatten() {
                        let Paint::Pattern(pattern) = paint else { continue };
                        let (across, down) = path.abs_transform().pre_concat(pattern.transform()).get_scale();
                        let (across, down) = (f64::from(across) * scale, f64::from(down) * scale);
                        let tile = f64::from(pattern.rect().width()) * across * f64::from(pattern.rect().height()) * down;
                        most = most.max(tile + self.weigh(pattern.root(), scale * across.max(down).max(1.))?);
                    }
                    most
                }
                Node::Image(_) => 0.,
            });
        }
        let mut clip = group.clip_path();
        while let Some(path) = clip {
            inside = inside.max(self.weigh(path.root(), scale)?);
            clip = path.clip_path();
        }
        let mut mask = group.mask();
        while let Some(next) = mask {
            inside = inside.max(self.weigh(next.root(), scale)?);
            mask = next.mask();
        }
        Some(own + inside)
    }
}

fn sealed_options() -> Options<'static> {
    let used = AtomicU64::new(0);
    Options {
        image_href_resolver: ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(move |_, data, _| embedded(data, &used)),
        },
        font_resolver: FontResolver {
            select_font: Box::new(select_font),
            select_fallback: FontResolver::default_fallback_selector(),
        },
        ..Options::default()
    }
}

/// A picture embedded in the file, while they fit in memory together. An SVG inside an SVG is left
/// out: it would pass by the checks above.
fn embedded(data: Arc<Vec<u8>>, used: &AtomicU64) -> Option<ImageKind> {
    let format = image::guess_format(&data).ok()?;
    let (width, height) = ImageReader::with_format(Cursor::new(data.as_slice()), format).into_dimensions().ok()?;
    let pixels = u64::from(width) * u64::from(height);
    if used.fetch_add(pixels, Ordering::Relaxed).saturating_add(pixels) > MAX_PIXELS as u64 {
        return None;
    }
    match format {
        ImageFormat::Png => Some(ImageKind::PNG(data)),
        ImageFormat::Jpeg => Some(ImageKind::JPEG(data)),
        ImageFormat::Gif => Some(ImageKind::GIF(data)),
        ImageFormat::WebP => Some(ImageKind::WEBP(data)),
        _ => None,
    }
}

/// The asked font, else a plain one. The computer's fonts are listed only when a drawing has text.
fn select_font(font: &resvg::usvg::Font, fonts: &mut Arc<fontdb::Database>) -> Option<fontdb::ID> {
    static SYSTEM: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });
    if fonts.is_empty() {
        *fonts = SYSTEM.clone();
    }
    let plain = fontdb::Query { families: &[fontdb::Family::SansSerif], ..Default::default() };
    let asked = FontResolver::default_font_selector()(font, fonts);
    asked.or_else(|| fonts.query(&plain)).or_else(|| fonts.faces().next().map(|face| face.id))
}

#[cfg(test)]
mod tests {
    use super::{Drawing, draw, has_small_entities};
    use crate::media::Problem;

    fn svg(body: &str) -> String {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' \
             width='20' height='10'>{body}</svg>"
        )
    }

    fn drawn(text: &str) -> Drawing {
        draw(text.as_bytes().to_vec()).unwrap_or_else(|problem| panic!("{problem:?}: {text:.300}"))
    }

    fn is_blank(drawing: &Drawing) -> bool {
        drawing.frame.buffer().pixels().all(|p| p[3] == 0)
    }

    fn base64(data: &[u8]) -> String {
        const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let groups = data.chunks(3).map(|three| {
            let bits = three.iter().fold(0, |bits, b| bits << 8 | usize::from(*b)) << (8 * (3 - three.len()));
            (0..4).map(|n| if n > three.len() { '=' } else { LETTERS[bits >> (18 - 6 * n) & 63] as char }).collect()
        });
        groups.collect::<Vec<String>>().concat()
    }

    fn red_png() -> Vec<u8> {
        let mut png = std::io::Cursor::new(Vec::new());
        let red = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
        red.write_to(&mut png, image::ImageFormat::Png).expect("encodes");
        png.into_inner()
    }

    #[test]
    fn draws_shapes_text_and_embedded_pictures() {
        let drawing = drawn(&svg("<rect width='20' height='10' fill='#f00'/>"));
        assert_eq!((drawing.width, drawing.height), (20., 10.));
        assert_eq!(drawing.frame.buffer().get_pixel(500, 200).0, [0, 0, 255, 255], "blue comes first");
        assert!(!is_blank(&drawn(&svg("<text y='9' font-size='9'>Hi</text>"))));
        let data = base64(&red_png());
        let picture = format!("<image width='20' height='10' xlink:href='data:image/png;base64,{data}'/>");
        assert!(!is_blank(&drawn(&svg(&picture))));
        // An SVG inside an SVG would pass by the checks.
        let inner = base64(svg("<rect width='9' height='9'/>").as_bytes());
        let nested = format!("<image width='9' height='9' href='data:image/svg+xml;base64,{inner}'/>");
        assert!(is_blank(&drawn(&svg(&nested))));
    }

    /// Every way to name a file, aimed at a real picture and at a pipe: opening the pipe would wait
    /// forever, and the picture would show.
    #[cfg(unix)]
    #[test]
    fn a_hostile_drawing_opens_no_file() {
        let dir = std::env::temp_dir().join(format!("cozzle-svg-{}", crate::ipc::token()));
        std::fs::create_dir(&dir).expect("temp dir is writable");
        let (picture, pipe) = (dir.join("red.png"), dir.join("pipe.png"));
        std::fs::write(&picture, red_png()).expect("temp dir is writable");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status().expect("mkfifo runs");
        assert!(made.success());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
        listener.set_nonblocking(true).expect("a listener");
        let site = format!("http://{}/a.png", listener.local_addr().expect("an address"));
        let mut targets = vec![site, r"\\127.0.0.1\share\a.png".to_owned()];
        for path in [&picture, &pipe] {
            let path = path.to_string_lossy();
            let up = "../".repeat(40);
            targets.extend([path.to_string(), format!("file://{path}"), format!("#/{up}{path}"), format!("{up}{path}")]);
        }
        for target in targets {
            let hidden: String = target.chars().map(|c| format!("&#{};", c as u32)).collect();
            let bodies = [
                format!("<image width='20' height='10' href='{target}'/>"),
                format!("<image width='20' height='10' xlink:href='{target}'/>"),
                format!("<image width='20' height='10' href='{hidden}'/>"),
                "<image width='20' height='10' href='&e;'/>".to_owned(),
                format!("<filter id='f'><feImage href='{target}'/></filter><rect width='9' height='9' filter='url(#f)'/>"),
                format!("<style>@import url({target}); rect {{ fill: url({target}) none }}</style><rect width='9' height='9'/>"),
                format!("<use href='{target}#a'/><script href='{target}'/><foreignObject><img src='{target}'/></foreignObject>"),
            ];
            for body in bodies {
                let entity = format!("<!DOCTYPE svg SYSTEM '{target}' [<!ENTITY e '{target}'><!ENTITY x SYSTEM '{target}'>]>");
                let text = format!("{entity}{}", svg(&body));
                let (done, result) = std::sync::mpsc::channel();
                std::thread::spawn(move || done.send(draw(text.into_bytes())));
                let result = result.recv_timeout(std::time::Duration::from_secs(60)).expect("opened the pipe");
                let is_red = |d: Drawing| d.frame.buffer().pixels().any(|p| p[2] > 0);
                assert!(!result.is_ok_and(is_red), "{body}");
            }
        }
        assert!(listener.accept().is_err(), "connected");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drawings_that_unfold_without_end_are_refused() {
        let refused = |text: String| match draw(text.into_bytes()) {
            Err(problem) => assert_ne!(problem, Problem::Empty),
            Ok(_) => panic!("drawn"),
        };
        let doubled = |tag: &str, link: &dyn Fn(usize) -> String| -> String {
            (0..40).map(|n| format!("<{tag} id='a{n}'>{0}{0}</{tag}>", link(n + 1))).collect()
        };
        refused(svg(&(doubled("g", &|n| format!("<use href='#a{n}'/>")) + "<use href='#a0'/>")));
        let masked = doubled("mask", &|n| format!("<rect width='9' height='9' mask='url(#a{n})'/>"));
        refused(svg(&(masked + "<rect width='9' height='9' mask='url(#a0)'/>")));
        refused(svg("<g id='a'><use href='#b'/><use href='#b'/></g><g id='b'><use href='#a'/><use href='#a'/></g>"));
        refused(svg(&format!("{}{}", "<g>".repeat(100_000), "</g>".repeat(100_000))));
        refused(svg(
            "<pattern id='p' width='900000' height='900000' patternUnits='userSpaceOnUse'><rect width='9' height='9'/>\
             </pattern><rect width='20' height='10' fill='url(#p)'/>",
        ));
        let corners = "L1 1".repeat(100_000);
        refused(svg(&format!(
            "<marker id='m'>{}</marker><path d='M0 0{corners}' marker-mid='url(#m)'/>",
            "<path d='M0 0L1 1'/>".repeat(100)
        )));
        let laughs: String = (1..10).map(|n| format!("<!ENTITY l{n} '{}'>", format!("&l{};", n - 1).repeat(10))).collect();
        refused(format!("<!DOCTYPE svg [<!ENTITY l0 'ha'>{laughs}]>{}", svg("<text>&l9;</text>")));
        let long = "a".repeat(1000);
        let many = "&l;".repeat(200_000);
        assert!(!has_small_entities(&format!("<!DOCTYPE svg [<!ENTITY l '{long}'>]>{}", svg(&many))));
    }

    #[test]
    fn deep_layers_are_drawn_smaller_instead_of_filling_memory() {
        let open = "<g opacity='.9'>".repeat(60);
        let text = svg(&format!("{open}<rect width='20' height='10'/>{}", "</g>".repeat(60)));
        assert!(!is_blank(&drawn(&text)));
    }

    proptest::proptest! {
        #[test]
        fn any_text_is_safe(text in "[ -~]{0,200}") {
            let _ = draw(svg(&text).into_bytes());
        }
    }
}
