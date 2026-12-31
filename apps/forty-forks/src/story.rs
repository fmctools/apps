//! What a script is made of, and the walker that reads one. A script is a flat list of nodes read top to bottom;
//! `Go`, `If` and a choice's option jump to a `Label` further down, never back, so every walk ends.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fx {
    /// Turns a flag on.
    Set(u8),
    /// Adds to a counter.
    Add(u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cond {
    Has(u8),
    Not(u8),
    /// The counter is at least this.
    Min(u8, u8),
    /// The counter is under this.
    Below(u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opt {
    pub text: &'static str,
    /// The label to go on from; empty goes on with the node after the choice.
    pub go: &'static str,
    pub fx: &'static [Fx],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Label(&'static str),
    /// A message from her.
    Her(&'static str),
    /// A line from nobody: the day, or what she is doing while away.
    Sys(&'static str),
    Choice(&'static [Opt]),
    /// She is away this many minutes.
    Wait(u16),
    /// She sleeps until the morning.
    Night,
    If(Cond, &'static str),
    Go(&'static str),
    Do(Fx),
    End(u8),
}

pub const COUNTERS: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Vars {
    pub flags: u32,
    pub n: [u8; COUNTERS],
}

impl Vars {
    pub fn apply(&mut self, fx: Fx) {
        match fx {
            Fx::Set(f) => self.flags |= 1 << (f & 31),
            Fx::Add(c, by) => {
                let n = &mut self.n[usize::from(c) % COUNTERS];
                *n = n.saturating_add(by);
            }
        }
    }

    pub fn has(&self, flag: u8) -> bool {
        self.flags & (1 << (flag & 31)) != 0
    }

    pub fn test(&self, c: Cond) -> bool {
        match c {
            Cond::Has(f) => self.has(f),
            Cond::Not(f) => !self.has(f),
            Cond::Min(c, n) => self.n[usize::from(c) % COUNTERS] >= n,
            Cond::Below(c, n) => self.n[usize::from(c) % COUNTERS] < n,
        }
    }
}

/// The node after `label`, looked for after `from` only.
pub fn find(script: &[Node], from: usize, label: &str) -> Option<usize> {
    script.iter().enumerate().skip(from + 1).find(|(_, n)| matches!(n, Node::Label(l) if *l == label)).map(|(i, _)| i + 1)
}

/// What the reader meets next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Her(&'static str),
    Sys(&'static str),
    Choice(&'static [Opt]),
    /// Minutes, or `None` for the night.
    Wait(Option<u16>),
    End(u8),
    /// The script ran off its end or jumped nowhere: a script bug the host test rules out.
    Broken,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Walker {
    pub pc: usize,
    pub vars: Vars,
}

impl Walker {
    /// Follows labels, jumps and effects to the next thing to show. A message is passed; a choice, a wait and an
    /// ending stay current until [`Walker::choose`] or [`Walker::pass_wait`].
    pub fn next(&mut self, script: &[Node]) -> Step {
        loop {
            let Some(&node) = script.get(self.pc) else { return Step::Broken };
            let jump = match node {
                Node::Label(_) => None,
                Node::Do(fx) => {
                    self.vars.apply(fx);
                    None
                }
                Node::If(c, label) => self.vars.test(c).then_some(label),
                Node::Go(label) => Some(label),
                Node::Her(t) => {
                    self.pc += 1;
                    return Step::Her(t);
                }
                Node::Sys(t) => {
                    self.pc += 1;
                    return Step::Sys(t);
                }
                Node::Choice(opts) => return Step::Choice(opts),
                Node::Wait(m) => return Step::Wait(Some(m)),
                Node::Night => return Step::Wait(None),
                Node::End(id) => return Step::End(id),
            };
            match jump {
                None => self.pc += 1,
                Some(label) => match find(script, self.pc, label) {
                    Some(at) => self.pc = at,
                    None => return Step::Broken,
                },
            }
        }
    }

    /// Takes option `i` of the choice the walker stands on; its text, or `None` if there is no such option.
    pub fn choose(&mut self, script: &[Node], i: usize) -> Option<&'static str> {
        let Some(&Node::Choice(opts)) = script.get(self.pc) else { return None };
        let opt = opts.get(i)?;
        let to = if opt.go.is_empty() { self.pc + 1 } else { find(script, self.pc, opt.go)? };
        for &fx in opt.fx {
            self.vars.apply(fx);
        }
        self.pc = to;
        Some(opt.text)
    }

    pub fn pass_wait(&mut self, script: &[Node]) -> bool {
        let on_wait = matches!(script.get(self.pc), Some(Node::Wait(_) | Node::Night));
        if on_wait {
            self.pc += 1;
        }
        on_wait
    }
}

#[cfg(test)]
mod tests {
    use super::Node::*;
    use super::*;

    const TINY: &[Node] = &[
        Her("a"),
        Choice(&[Opt { text: "x", go: "left", fx: &[Fx::Set(1)] }, Opt { text: "y", go: "", fx: &[Fx::Add(0, 2)] }]),
        Her("right"),
        Go("join"),
        Label("left"),
        Her("left"),
        Label("join"),
        If(Cond::Min(0, 2), "big"),
        Wait(5),
        End(0),
        Label("big"),
        Night,
        End(1),
    ];

    #[test]
    fn walks_messages_choices_and_branches() {
        let mut w = Walker::default();
        assert_eq!(w.next(TINY), Step::Her("a"));
        assert!(matches!(w.next(TINY), Step::Choice(o) if o.len() == 2));
        assert!(matches!(w.next(TINY), Step::Choice(_)), "a choice stays until one is taken");
        assert_eq!(w.choose(TINY, 2), None);
        assert_eq!(w.choose(TINY, 0), Some("x"));
        assert!(w.vars.has(1));
        assert_eq!(w.next(TINY), Step::Her("left"));
        assert_eq!(w.next(TINY), Step::Wait(Some(5)));
        assert!(w.pass_wait(TINY) && !w.pass_wait(TINY));
        assert_eq!(w.next(TINY), Step::End(0));

        let mut w = Walker::default();
        w.next(TINY);
        w.next(TINY);
        assert_eq!(w.choose(TINY, 1), Some("y"));
        assert_eq!(w.next(TINY), Step::Her("right"));
        assert_eq!(w.next(TINY), Step::Wait(None));
        w.pass_wait(TINY);
        assert_eq!(w.next(TINY), Step::End(1));
    }

    #[test]
    fn a_jump_never_goes_back_and_a_bad_one_is_broken() {
        let back: &[Node] = &[Label("top"), Her("a"), Go("top")];
        let mut w = Walker::default();
        assert_eq!(w.next(back), Step::Her("a"));
        assert_eq!(w.next(back), Step::Broken);
        assert_eq!(Walker::default().next(&[]), Step::Broken);
    }

    #[test]
    fn counters_saturate_and_conditions_read_them() {
        let mut v = Vars::default();
        v.apply(Fx::Add(2, 250));
        v.apply(Fx::Add(2, 250));
        assert_eq!(v.n[2], 255);
        assert!(v.test(Cond::Min(2, 255)) && !v.test(Cond::Below(2, 255)) && v.test(Cond::Not(3)));
    }
}
