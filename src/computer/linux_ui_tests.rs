//! The confirmation and the sign on a real display (`scripts/check-computer-linux.sh`), with presses that programs make.
//! A press on a real mouse cannot be tried there.

use std::process::Command;

use super::*;

const LIMIT: Duration = Duration::from_secs(60);

fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    let until = Instant::now() + LIMIT;
    while !is_so() {
        assert!(Instant::now() < until, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs `f` on the thread of the windows and waits for its answer.
fn on_windows<R: Send + 'static>(f: impl FnOnce(&Windows) -> R + Send + 'static) -> R {
    let (send, wait) = mpsc::channel();
    on_main(move || drop(send.send(WINDOWS.with_borrow(f))));
    wait.recv_timeout(LIMIT).expect("the windows answer")
}

fn labels(window: &gtk::Window) -> Vec<(String, (i32, i32))> {
    fn walk(widget: &gtk::Widget, window: &gtk::Window, out: &mut Vec<(String, (i32, i32))>) {
        let text = widget.downcast_ref::<gtk::Button>().and_then(|b| b.label()).or_else(|| widget.downcast_ref::<gtk::Label>().map(|l| l.text()));
        let size = widget.allocation();
        let middle = widget.translate_coordinates(window, size.width() / 2, size.height() / 2);
        if let (Some(text), Some(middle)) = (text, middle) {
            let (_, x, y) = window.window().map(|w| w.origin()).unwrap_or_default();
            out.push((text.to_string(), (x + middle.0, y + middle.1)));
        }
        if let Some(inside) = widget.downcast_ref::<gtk::Container>() {
            inside.children().iter().for_each(|child| walk(child, window, out));
        }
    }
    let mut out = Vec::new();
    walk(window.upcast_ref(), window, &mut out);
    out
}

fn on_card(text: &'static str) -> Option<(i32, i32)> {
    on_windows(move |w| w.card.as_ref().and_then(|card| labels(card).into_iter().find(|(own, _)| own == text)).map(|(_, at)| at))
}

/// A click that a program makes, through the test extension of X.
fn click((x, y): (i32, i32)) {
    let done = Command::new("xdotool").args(["mousemove", "--sync", &x.to_string(), &y.to_string(), "click", "1"]).status();
    assert!(done.unwrap().success());
}

/// Tells the state of the windows when the test fails.
struct Tells {
    x11: X11,
    cards: RefCell<Vec<Arc<Watched>>>,
}

impl Drop for Tells {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        for card in &*self.cards.borrow() {
            let number = card.number.load(Ordering::Relaxed);
            let yes = card.yes.lock().map(|yes| *yes);
            eprintln!("card {number:#x}: covered {}, by {:?}, Allow at {yes:?}", self.x11.is_covered(number), self.x11.covering_name(number));
        }
        eprintln!("{}", self.x11.tell());
    }
}

/// One test: the windows belong to one thread of the process.
#[test]
#[ignore = "needs the desktop of scripts/check-computer-linux.sh"]
fn no_program_says_yes_for_the_person_and_anybody_may_stop() {
    std::thread::spawn(|| {
        init().unwrap();
        // Neither the user nor the desktop puts code or a look of their own into it.
        let settings = gtk::Settings::default().unwrap();
        assert_eq!((settings.gtk_modules().as_deref(), settings.gtk_theme_name().as_deref()), (Some(""), Some(THEME)));
        gtk::main();
    });
    crate::i18n::set("en");
    let tells = Tells { x11: X11::connect().unwrap(), cards: RefCell::default() };
    let ui = LinuxUi::new(true);
    let (stops, stopped) = mpsc::channel();
    let stops = Mutex::new(stops);
    assert!(ui.stop.set(Arc::new(move || _ = stops.lock().unwrap().send(()))).is_ok());
    let question = Question::Use { agent: "Claude Code".into(), app: "Notes".into(), id: "notes".into(), level: Level::Control, reason: "To try".into(), for_all: true };
    let is_gone = Arc::new(AtomicBool::new(false));
    let ask = || {
        let (ui, question, is_gone) = (ui.clone(), question.clone(), is_gone.clone());
        std::thread::spawn(move || ui.ask(&question, &|| is_gone.load(Ordering::SeqCst)))
    };

    let asked = ask();
    wait_for("the card", || on_card("Allow").is_some());
    let number = on_windows(|w| {
        let own = w.card.as_ref().and_then(|card| card.window()).expect("shown");
        // SAFETY: a live window of the X11 backend.
        u32::try_from(unsafe { gdk_x11_window_get_xid(own.to_glib_none().0) }).unwrap()
    });
    let x11 = X11::connect().unwrap();
    wait_for("a card in plain view", || !x11.is_covered(number));
    assert!(x11.is_covered(u32::MAX >> 4), "a window that is not there");
    // Long after the second in plain view, so only the kind of the press counts.
    std::thread::sleep(SETTLES * 2);
    wait_for("the hint", || {
        click(on_card("Allow").expect("the card is still there"));
        on_card(tr("computer.card.real_mouse")).is_some()
    });
    // A press without any event, as accessibility makes it.
    on_main(|| WINDOWS.with_borrow(|w| {
        fn press(widget: &gtk::Widget) {
            if let Some(button) = widget.downcast_ref::<gtk::Button>().filter(|b| b.label().is_some_and(|l| l == "Allow")) {
                button.clicked();
            }
            if let Some(inside) = widget.downcast_ref::<gtk::Container>() {
                inside.children().iter().for_each(press);
            }
        }
        press(w.card.as_ref().unwrap().upcast_ref());
    }));
    assert!(on_card("Allow").is_some() && !asked.is_finished(), "no program says yes");

    // A window of another program over the card.
    let (x, y) = on_card("Allow").unwrap();
    let mut over = Command::new("/usr/bin/python3")
        .args([concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/computer-linux-app.py"), "--over", &x.to_string(), &y.to_string()])
        .spawn()
        .unwrap();
    wait_for("a covered card", || x11.is_covered(number));
    assert!(x11.covering_name(number).is_some_and(|name| name.contains("python")));
    over.kill().unwrap();
    over.wait().unwrap();
    wait_for("a card in plain view again", || !x11.is_covered(number));

    // A window of another program inside the card, and beside it in the frame of the window manager.
    let frame = x11.frame_around(number).expect("the window manager put a frame around it");
    for place in [number, frame] {
        let other = x11.put_inside(place);
        wait_for("a card with a stranger in it", || x11.is_covered(number));
        x11.take_away(other);
        wait_for("the card alone", || !x11.is_covered(number));
    }

    // Another program makes the card clear.
    let opacity = |args: &[&str]| {
        let id = number.to_string();
        assert!(Command::new("xprop").args(["-id", &id]).args(args).status().unwrap().success());
    };
    opacity(&["-f", "_NET_WM_WINDOW_OPACITY", "32c", "-set", "_NET_WM_WINDOW_OPACITY", "1000"]);
    wait_for("a card that is clear", || x11.is_covered(number));
    opacity(&["-remove", "_NET_WM_WINDOW_OPACITY"]);
    wait_for("a solid card", || !x11.is_covered(number));

    // Saying no needs no real device and takes a key too.
    on_main(|| WINDOWS.with_borrow(|w| {
        let card = w.card.as_ref().unwrap();
        card.present();
        card.child_focus(gtk::DirectionType::TabForward);
    }));
    wait_for("the keyboard in the card", || on_windows(|w| w.card.as_ref().is_some_and(|card| card.has_toplevel_focus())));
    assert!(Command::new("xdotool").args(["key", "space"]).status().unwrap().success());
    assert_eq!(asked.join().unwrap(), Said::No);
    wait_for("no card", || on_windows(|w| w.card.is_none()));

    let asked = ask();
    wait_for("the next card", || on_card("Allow").is_some());
    is_gone.store(true, Ordering::SeqCst);
    assert_eq!(asked.join().unwrap(), Said::Nothing);

    // A click counts only where the pointer rested for a while.
    let watched = Arc::new(Watched::new().unwrap());
    tells.cards.borrow_mut().push(watched.clone());
    let (card, shown) = (watched.clone(), question.clone());
    on_main(move || show_card(&shown, mpsc::channel().0, &card));
    wait_for("the card", || on_card("Allow").is_some() && watched.look());
    let point_at = |(x, y): (i32, i32)| {
        assert!(Command::new("xdotool").args(["mousemove", "--sync", &x.to_string(), &y.to_string()]).status().unwrap().success());
    };
    // Known from the start: else the first click of the person never counts.
    assert_ne!(*watched.yes.lock().unwrap(), Rect::default(), "the place of the button");
    point_at((2, 2));
    watched.look();
    assert!(!watched.takes_click(), "the pointer is somewhere else");
    point_at(on_card("Allow").unwrap());
    watched.look();
    std::thread::sleep(POINTER_RESTS * 2);
    watched.look();
    assert!(watched.takes_click());
    point_at(on_card("Don't Allow").unwrap());
    watched.look();
    assert!(!watched.takes_click(), "on the other button");

    // A card inside the window of another program, and one whose window manager is not the one of the first look.
    let (one, other) = (X11::connect().unwrap(), X11::connect().unwrap());
    let root = one.root();
    let (card, holder) = (one.put_inside(root), other.put_inside(root));
    other.show(holder, false);
    let look = X11::connect().unwrap();
    assert!(!look.is_covered(card));
    one.move_into(card, holder);
    other.show(holder, true);
    assert!(look.is_covered(card), "inside the window of a stranger");
    one.move_into(card, root);
    other.show(holder, false);
    assert!(!look.is_covered(card));
    look.saw_manager(holder);
    assert!(look.is_covered(card), "another window manager");
    one.take_away(card);

    ui.show_sign("Claude Code", "Notes", Level::Control);
    let on_sign = |text: &'static str| on_windows(move |w| w.sign.as_ref().and_then(|sign| labels(sign).into_iter().find(|(own, _)| own.contains(text))));
    assert!(on_sign("Claude Code is using Notes").unwrap().0.contains("without asking"));
    // The window manager puts it somewhere first, and a click there would miss it.
    wait_for("the sign at the top", || on_windows(|w| w.sign.as_ref().is_some_and(|sign| sign.position().1 == GAP)));
    click(on_sign("Stop").unwrap().1);
    stopped.recv_timeout(LIMIT).expect("the button stops");
    let by_key = ui.clone();
    assert!(X11::connect().unwrap().on_stop_key(move || by_key.press_stop()));
    assert!(!X11::connect().unwrap().on_stop_key(|| ()), "another program has the key");
    assert!(Command::new("xdotool").args(["key", "ctrl+alt+Escape"]).status().unwrap().success());
    stopped.recv_timeout(LIMIT).expect("the key stops");

    ui.show_request("Claude Code", "Pick a file");
    wait_for("the request", || on_sign("Pick a file").is_some());
    // The sign grows for it, so the first click can come too early.
    wait_for("the answer", || {
        click(on_sign("Done").unwrap().1);
        ui.request_answer() == Some(true)
    });
    ui.hide_request();
    wait_for("no request", || on_sign("Pick a file").is_none());
}
