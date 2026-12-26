//! Pictures a program sent once and places with characters (Kitty graphics, Unicode placeholders).
//! Claude Code does not send them again when the app reattaches, so the terminal host keeps them
//! longer than the output they came with.

use std::collections::VecDeque;

const START: &[u8] = b"\x1b_G";
const END: &[u8] = b"\x1b\\";
/// The protocol sends at most 4096 bytes of data in one command.
const MAX_COMMAND: usize = 8 * 1024;
/// Commands kept for one terminal. The oldest pictures go first.
const MAX_KEPT: usize = 8 * 1024 * 1024;
const MAX_PICTURES: usize = 256;
const MAX_PLACEMENTS: usize = 16;
/// Well below `pty_proto::MAX_FRAME`: `replayable` can make short commands almost twice as long.
const PIECE: usize = 1024 * 1024;

struct Picture {
    id: Vec<u8>,
    /// The commands with its data.
    parts: Vec<Vec<u8>>,
    /// The latest command for each placement id, the oldest first.
    placements: Vec<(Vec<u8>, Vec<u8>)>,
    size: usize,
}

impl Picture {
    fn new(id: Vec<u8>, command: &[u8]) -> Self {
        Self { id, parts: vec![command.to_vec()], placements: Vec::new(), size: command.len() }
    }

    fn add_part(&mut self, command: &[u8]) {
        self.parts.push(command.to_vec());
        self.size += command.len();
    }

    fn place(&mut self, placement: &[u8], command: &[u8]) {
        let old = self.placements.iter().position(|(id, _)| id == placement);
        if let Some(at) = old.or((self.placements.len() >= MAX_PLACEMENTS).then_some(0)) {
            self.size -= self.placements.remove(at).1.len();
        }
        self.placements.push((placement.to_vec(), command.to_vec()));
        self.size += command.len();
    }

    fn unplace(&mut self, placement: &[u8]) {
        if let Some(at) = self.placements.iter().position(|(id, _)| id == placement) {
            self.size -= self.placements.remove(at).1.len();
        }
    }

    fn commands(&self) -> impl Iterator<Item = &Vec<u8>> {
        self.parts.iter().chain(self.placements.iter().map(|(_, command)| command))
    }
}

#[derive(Default)]
pub struct KeptPictures {
    /// Whole pictures, the oldest first.
    whole: VecDeque<Picture>,
    /// The picture whose parts still come.
    coming: Option<Picture>,
    /// The start of a command, or of what may become one.
    open: Vec<u8>,
}

impl KeptPictures {
    pub fn feed(&mut self, data: &[u8]) {
        if self.open.is_empty() && !data.contains(&0x1b) {
            return;
        }
        self.open.extend_from_slice(data);
        let open = std::mem::take(&mut self.open);
        let mut rest = open.as_slice();
        while let Some(at) = find(rest, START) {
            rest = &rest[at..];
            let Some(end) = find(&rest[START.len()..], END) else {
                if rest.len() <= MAX_COMMAND {
                    self.open = rest.to_vec();
                }
                return;
            };
            let len = START.len() + end + END.len();
            self.command(&rest[..len]);
            rest = &rest[len..];
        }
        let cut = (1..START.len()).rev().find(|n| rest.ends_with(&START[..*n])).unwrap_or(0);
        self.open = rest[rest.len() - cut..].to_vec();
    }

    /// The commands that bring the pictures back, in pieces that each fit a frame. A piece holds whole
    /// commands: the app looks at the first one on its own.
    pub fn replay(&self) -> Vec<Vec<u8>> {
        let mut pieces: Vec<Vec<u8>> = Vec::new();
        for command in self.whole.iter().flat_map(Picture::commands) {
            match pieces.last_mut() {
                Some(piece) if piece.len() + command.len() <= PIECE => piece.extend_from_slice(command),
                _ => pieces.push(command.clone()),
            }
        }
        pieces
    }

    fn command(&mut self, command: &[u8]) {
        let body = &command[START.len()..command.len() - END.len()];
        let keys = body.split(|b| *b == b';').next().unwrap_or_default();
        let value = |key: &[u8]| keys.split(|b| *b == b',').find_map(|k| k.strip_prefix(key)?.strip_prefix(b"="));
        let is_last = value(b"m") != Some(b"1");
        match (value(b"a"), value(b"i")) {
            (Some(b"T"), Some(id)) if value(b"U") == Some(b"1") => {
                self.whole.retain(|kept| kept.id != id);
                self.coming = Some(Picture::new(id.to_vec(), command));
                self.finish(is_last);
            }
            (None, id) if self.coming.as_ref().is_some_and(|coming| id.is_none_or(|id| coming.id == id)) => {
                if let Some(coming) = &mut self.coming {
                    coming.add_part(command);
                }
                self.finish(is_last);
            }
            // The same id with other data, not placed with characters. Without `a` it is `t`.
            (None | Some(b"t" | b"T"), id) => {
                self.coming = None;
                self.whole.retain(|kept| Some(kept.id.as_slice()) != id);
            }
            (Some(b"p"), Some(id)) => {
                if let Some(kept) = self.whole.iter_mut().find(|kept| kept.id == id) {
                    kept.place(value(b"p").unwrap_or_default(), command);
                }
            }
            // Other deletes choose what is drawn on the screen, never pictures placed with characters.
            (Some(b"d"), Some(id)) if matches!(value(b"d"), Some(b"i" | b"I")) => match value(b"p") {
                Some(placement) => self.whole.iter_mut().filter(|kept| kept.id == id).for_each(|k| k.unplace(placement)),
                None => self.whole.retain(|kept| kept.id != id),
            },
            (Some(b"d"), _) => {}
            _ => self.coming = None,
        }
        self.drop_oldest();
    }

    fn finish(&mut self, is_last: bool) {
        if is_last {
            self.whole.extend(self.coming.take());
        }
    }

    fn drop_oldest(&mut self) {
        while self.whole.len() > MAX_PICTURES || self.whole.iter().map(|kept| kept.size).sum::<usize>() > MAX_KEPT {
            self.whole.pop_front();
        }
        self.coming.take_if(|coming| coming.size > MAX_KEPT);
    }
}

fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|w| w == what)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(output: &[u8]) -> String {
        let mut pictures = KeptPictures::default();
        pictures.feed(output);
        String::from_utf8(pictures.replay().concat())
            .expect("ASCII")
            .replace('\x1b', "^")
    }

    /// The commands Claude Code 2.1.358 sends for a thumbnail.
    #[test]
    fn keeps_whole_pictures_wherever_the_output_is_cut() {
        let output =
            b"a\x1b_Ga=T,U=1,q=2,i=7,c=30,r=8,p=1,m=1;AA\x1b\\\x1b_Gm=0;BB\x1b\\\x1b[1mtext\
            \x1b_Ga=p,U=1,q=2,i=7,c=30,r=8,p=1\x1b\\\x1b_Ga=T,U=1,i=8,m=1;CC\x1b\\";
        let whole = "^_Ga=T,U=1,q=2,i=7,c=30,r=8,p=1,m=1;AA^\\^_Gm=0;BB^\\^_Ga=p,U=1,q=2,i=7,c=30,r=8,p=1^\\";
        assert_eq!(kept(output), whole, "the one still coming is left out");
        for cut in 1..output.len() {
            let mut pictures = KeptPictures::default();
            pictures.feed(&output[..cut]);
            pictures.feed(&output[cut..]);
            assert_eq!(
                pictures.replay().concat(),
                whole.replace('^', "\x1b").as_bytes(),
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn forgets_deleted_replaced_and_directly_drawn_pictures() {
        assert_eq!(
            kept(b"\x1b_Ga=T,U=1,i=1;A\x1b\\\x1b_Ga=T,U=1,i=1;B\x1b\\"),
            "^_Ga=T,U=1,i=1;B^\\"
        );
        assert_eq!(
            kept(b"\x1b_Ga=T,U=1,i=1;A\x1b\\\x1b_Ga=d,d=I,i=1,q=2\x1b\\"),
            ""
        );
        // A delete of what is drawn on the screen leaves pictures placed with characters, as the engine does.
        for screen in ["a=d", "a=d,d=A", "a=d,d=a,i=1", "a=d,d=Z,z=1"] {
            assert_eq!(kept(format!("\x1b_Ga=T,U=1,i=1;A\x1b\\\x1b_G{screen}\x1b\\").as_bytes()), "^_Ga=T,U=1,i=1;A^\\");
        }
        let placed = "\x1b_Ga=T,U=1,i=1;A\x1b\\\x1b_Ga=p,U=1,i=1,p=1\x1b\\\x1b_Ga=p,U=1,i=1,p=2\x1b\\";
        let left = kept(format!("{placed}\x1b_Ga=d,d=i,i=1,p=1\x1b\\").as_bytes());
        assert_eq!(left, "^_Ga=T,U=1,i=1;A^\\^_Ga=p,U=1,i=1,p=2^\\");
        // The id with another picture that is not placed with characters.
        for again in ["a=t,i=1", "a=T,i=1", "i=1"] {
            assert_eq!(kept(format!("{placed}\x1b_G{again};B\x1b\\").as_bytes()), "", "{again}");
        }
        assert_ne!(kept(format!("{placed}\x1b_Ga=q,i=1;B\x1b\\").as_bytes()), "", "only a question");
        // Drawn where the cursor is: again at another time, it would show in the wrong place.
        assert_eq!(kept(b"\x1b_Ga=T,i=1,m=1;A\x1b\\\x1b_Gm=0;B\x1b\\"), "");
    }

    #[test]
    fn the_oldest_pictures_go_first() {
        let mut pictures = KeptPictures::default();
        let part = "A".repeat(4096);
        for id in 0..5 {
            pictures.feed(format!("\x1b_Ga=T,U=1,i={id},m=1;{part}\x1b\\").as_bytes());
            for _ in 0..500 {
                pictures.feed(format!("\x1b_Gm=1;{part}\x1b\\").as_bytes());
            }
            pictures.feed(b"\x1b_Gm=0;\x1b\\");
        }
        let pieces = pictures.replay();
        assert!(pieces.len() > 1 && pieces.iter().all(|piece| piece.len() <= PIECE));
        assert!(pieces.iter().all(|piece| piece.starts_with(START) && piece.ends_with(END)));
        let replay = pieces.concat();
        assert!(replay.len() <= MAX_KEPT);
        assert!(
            replay.starts_with(b"\x1b_Ga=T,U=1,i=1,"),
            "{:?}",
            String::from_utf8_lossy(&replay[..20])
        );
        // An endless command is not collected.
        pictures.feed(b"\x1b_Ga=T,U=1,i=9;");
        pictures.feed(&vec![b'A'; 2 * MAX_COMMAND]);
        assert!(pictures.open.is_empty());
    }

    #[test]
    fn a_program_that_keeps_placing_does_not_grow_it() {
        let mut pictures = KeptPictures::default();
        pictures.feed(b"\x1b_Ga=T,U=1,i=1;A\x1b\\");
        for columns in 0..1000 {
            pictures.feed(format!("\x1b_Ga=p,U=1,i=1,p=1,c={columns}\x1b\\").as_bytes());
        }
        let replay = pictures.replay().concat();
        assert_eq!(replay, b"\x1b_Ga=T,U=1,i=1;A\x1b\\\x1b_Ga=p,U=1,i=1,p=1,c=999\x1b\\", "the latest one");
        for placement in 0..1000 {
            pictures.feed(format!("\x1b_Ga=p,U=1,i=1,p={placement}\x1b\\").as_bytes());
        }
        assert_eq!(pictures.whole[0].placements.len(), MAX_PLACEMENTS);
        assert_eq!(pictures.whole[0].size, pictures.replay().concat().len());
        for id in 0..1000 {
            pictures.feed(format!("\x1b_Ga=T,U=1,i={id};A\x1b\\").as_bytes());
        }
        assert_eq!(pictures.whole.len(), MAX_PICTURES);
    }
}
