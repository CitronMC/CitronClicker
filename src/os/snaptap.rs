//! snaptap's bookkeeping, apart from any hook so it can be tested: of two opposite movement keys
//! held at once, the one pressed last wins. pressing a key while its opposite is held lifts the
//! opposite (the game sees it go up); letting go brings the opposite back if it's still held.

/// a key to send by scancode: (scancode, extended)
pub type Scan = (u16, bool);

/// forward, back, left, right: each key's vk, whether your finger is on it, whether snaptap has
/// told the game it went up while you still hold it, and the scancode to press it again with
pub struct SnapState {
    pub vk: [u16; 4],
    held: [bool; 4],
    lifted: [bool; 4],
    scan: [Scan; 4],
}

/// what to do with a key event: pass it on or swallow it, and maybe press or lift its opposite
#[derive(Debug, PartialEq, Eq)]
pub struct SnapAction {
    pub swallow: bool,
    /// (the key, true to lift it / false to press it)
    pub send: Option<(Scan, bool)>,
}

const PASS: SnapAction = SnapAction { swallow: false, send: None };

impl SnapState {
    pub const fn new() -> Self {
        Self { vk: [0; 4], held: [false; 4], lifted: [false; 4], scan: [(0, false); 4] }
    }

    /// start looking after `keys`; `held` says which are down already and their scancodes
    pub fn start(&mut self, keys: [u16; 4], held: [Option<Scan>; 4]) {
        *self = Self::new();
        self.vk = keys;
        for i in 0..4 {
            if let Some(sc) = held[i] {
                self.held[i] = true;
                self.scan[i] = sc;
            }
        }
    }

    /// stop: the keys it lifted that you still hold, to be pressed again
    pub fn stop(&mut self) -> Vec<Scan> {
        let again = (0..4).filter(|&i| self.lifted[i] && self.held[i]).map(|i| self.scan[i]).collect();
        *self = Self::new();
        again
    }

    /// one of your own key events. `pairs`: bit 0 forward and back, bit 1 left and right
    pub fn key(&mut self, pairs: u8, vk: u16, down: bool, scan: Scan) -> SnapAction {
        let Some(i) = self.vk.iter().position(|&v| v != 0 && v == vk) else { return PASS };
        if pairs & (1 << (i / 2)) == 0 {
            return PASS;
        }
        let j = i ^ 1; // forward<->back, left<->right
        if down {
            if self.held[i] {
                // a held key repeating: keep it quiet while its opposite has the say
                return SnapAction { swallow: self.lifted[i], send: None };
            }
            self.held[i] = true;
            self.lifted[i] = false;
            self.scan[i] = scan;
            if self.held[j] && !self.lifted[j] {
                self.lifted[j] = true;
                return SnapAction { swallow: false, send: Some((self.scan[j], true)) };
            }
            PASS
        } else {
            self.held[i] = false;
            if self.lifted[i] {
                // the game saw it go up when its opposite went down
                self.lifted[i] = false;
                return SnapAction { swallow: true, send: None };
            }
            if self.held[j] && self.lifted[j] {
                self.lifted[j] = false;
                return SnapAction { swallow: false, send: Some((self.scan[j], false)) };
            }
            PASS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u16 = 0x57;
    const S: u16 = 0x53;
    const A: u16 = 0x41;
    const D: u16 = 0x44;
    const KEYS: [u16; 4] = [W, S, A, D];

    fn sc(vk: u16) -> Scan {
        (vk + 0x100, false)
    }

    /// plays physical events through snaptap and returns what the game ends up seeing for each
    /// key: down or up
    struct Game {
        snap: SnapState,
        pairs: u8,
        down: std::collections::HashMap<u16, bool>,
    }

    impl Game {
        fn new(pairs: u8) -> Self {
            let mut snap = SnapState::new();
            snap.start(KEYS, [None; 4]);
            Self { snap, pairs, down: Default::default() }
        }
        fn press(&mut self, vk: u16, down: bool) {
            let act = self.snap.key(self.pairs, vk, down, sc(vk));
            if !act.swallow {
                self.down.insert(vk, down);
            }
            if let Some((s, up)) = act.send {
                self.down.insert(s.0 - 0x100, !up);
            }
        }
        fn is_down(&self, vk: u16) -> bool {
            self.down.get(&vk).copied().unwrap_or(false)
        }
    }

    #[test]
    fn the_newest_of_two_opposites_wins_and_the_other_comes_back() {
        let mut g = Game::new(0b11);
        g.press(D, true);
        assert!(g.is_down(D));
        g.press(A, true);
        assert!(g.is_down(A) && !g.is_down(D), "a pressed last wins");
        g.press(A, false);
        assert!(!g.is_down(A) && g.is_down(D), "letting go of a brings d back");
        g.press(D, false);
        assert!(!g.is_down(A) && !g.is_down(D));
    }

    #[test]
    fn letting_go_of_the_lifted_key_first_leaves_nothing_stuck() {
        let mut g = Game::new(0b11);
        g.press(D, true);
        g.press(A, true);
        g.press(D, false); // swallowed: the game already has d up
        assert!(g.is_down(A) && !g.is_down(D));
        g.press(A, false);
        assert!(!g.is_down(A) && !g.is_down(D));
    }

    #[test]
    fn repeats_of_a_lifted_key_are_swallowed() {
        let mut g = Game::new(0b11);
        g.press(D, true);
        g.press(A, true);
        let act = g.snap.key(0b11, D, true, sc(D));
        assert!(act.swallow && act.send.is_none());
        let act = g.snap.key(0b11, A, true, sc(A));
        assert!(!act.swallow, "the winner keeps repeating");
    }

    #[test]
    fn only_the_chosen_pairs_and_keys_are_touched() {
        let mut g = Game::new(0b10); // left and right only
        g.press(W, true);
        g.press(S, true);
        assert!(g.is_down(W) && g.is_down(S));
        g.press(D, true);
        g.press(A, true);
        assert!(g.is_down(A) && !g.is_down(D));
        let act = g.snap.key(0b10, 0x20, true, sc(0x20));
        assert_eq!(act, SnapAction { swallow: false, send: None });
    }

    #[test]
    fn stopping_presses_again_what_was_lifted_and_is_still_held() {
        let mut g = Game::new(0b11);
        g.press(W, true);
        g.press(S, true);
        assert_eq!(g.snap.stop(), vec![sc(W)]);
        let mut fresh = SnapState::new();
        fresh.start(KEYS, [Some(sc(W)), None, None, None]);
        // a key already held when it starts counts: pressing its opposite lifts it
        assert_eq!(fresh.key(0b11, S, true, sc(S)).send, Some((sc(W), true)));
    }
}
