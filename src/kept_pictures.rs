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

#[derive(Default)]
pub struct KeptPictures {
    /// Whole pictures by their id, the oldest first.
    whole: VecDeque<(Vec<u8>, Vec<u8>)>,
    /// The picture whose parts still come.
    coming: Option<(Vec<u8>, Vec<u8>)>,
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
        let cut = (1..START.len())
            .rev()
            .find(|n| rest.ends_with(&START[..*n]))
            .unwrap_or(0);
        self.open = rest[rest.len() - cut..].to_vec();
    }

    /// The commands that bring the pictures back.
    pub fn replay(&self) -> Vec<u8> {
        self.whole
            .iter()
            .flat_map(|(_, commands)| commands)
            .copied()
            .collect()
    }

    fn command(&mut self, command: &[u8]) {
        let body = &command[START.len()..command.len() - END.len()];
        let keys = body.split(|b| *b == b';').next().unwrap_or_default();
        let value = |key: &[u8]| {
            keys.split(|b| *b == b',')
                .find_map(|k| k.strip_prefix(key)?.strip_prefix(b"="))
        };
        let is_last = value(b"m") != Some(b"1");
        let id = value(b"i").map(<[u8]>::to_vec);
        match (value(b"a"), id) {
            (Some(b"T"), Some(id)) if value(b"U") == Some(b"1") => {
                self.whole.retain(|(kept, _)| *kept != id);
                self.coming = Some((id, command.to_vec()));
            }
            (Some(b"p"), Some(id)) => {
                if let Some((_, kept)) = self.whole.iter_mut().find(|(kept, _)| *kept == id)
                    && !kept.ends_with(command)
                {
                    kept.extend_from_slice(command);
                }
                return;
            }
            (Some(b"d"), Some(id)) => return self.whole.retain(|(kept, _)| *kept != id),
            (Some(b"d"), None) => return self.whole.clear(),
            (None, _) => match &mut self.coming {
                Some((_, coming)) => coming.extend_from_slice(command),
                None => return,
            },
            _ => {
                self.coming = None;
                return;
            }
        }
        if is_last {
            self.whole.extend(self.coming.take());
        }
        let size =
            |kept: &VecDeque<(Vec<u8>, Vec<u8>)>| kept.iter().map(|(_, c)| c.len()).sum::<usize>();
        while size(&self.whole) > MAX_KEPT {
            self.whole.pop_front();
        }
        if self
            .coming
            .as_ref()
            .is_some_and(|(_, coming)| coming.len() > MAX_KEPT)
        {
            self.coming = None;
        }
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
        String::from_utf8(pictures.replay())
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
                pictures.replay(),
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
        assert_eq!(kept(b"\x1b_Ga=T,U=1,i=1;A\x1b\\\x1b_Ga=d\x1b\\"), "");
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
        let replay = pictures.replay();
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
}
