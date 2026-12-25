//! What is not drawing: the wire to the server, what the server said, and the logic of each place. No user
//! interface here.

#[doc(hidden)]
pub mod ahead;
pub mod help;
pub mod net;
pub mod protocol;
pub mod rules;
pub mod state;
pub mod words;

/// A piece of the interface that can be shown alone, with `--part <name>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Graph,
    Terminal,
    Picture,
    Diff,
}

impl Part {
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "graph" => Ok(Self::Graph),
            "terminal" => Ok(Self::Terminal),
            "picture" => Ok(Self::Picture),
            "diff" => Ok(Self::Diff),
            _ => Err(format!("no part {name:?}: graph, terminal, picture or diff")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Part;

    #[test]
    fn a_part_is_read_from_its_name() {
        for (name, part) in [("graph", Part::Graph), ("terminal", Part::Terminal), ("picture", Part::Picture), ("diff", Part::Diff)] {
            assert_eq!(Part::parse(name), Ok(part));
        }
        assert_eq!(Part::parse("list"), Err("no part \"list\": graph, terminal, picture or diff".into()));
    }
}

// What only the page does, in a phone's or another computer's browser.
// not carried: follows the visual viewport, so the page grows back when the keyboard closes
// because: a phone browser’s viewport, only the page runs there
// not carried: does not shrink the page when the user pinch-zooms
// because: a phone browser’s viewport, only the page runs there
// not carried: falls back on the window when the browser has no visual viewport
// because: a phone browser’s viewport, only the page runs there
// not carried: moves the page to the view the browser panned and scrolled down to, both at once
// because: a phone browser’s viewport, only the page runs there
// not carried: leaves a page that scrolls on its own, or a pinch-zoomed view, where they are
// because: a phone browser’s viewport, only the page runs there
// not carried: sees the keyboard when the visual viewport is much shorter than the window
// because: a phone browser’s viewport, only the page runs there
// not carried: subscribes again for the computer’s key when the one the browser holds is for keys made before
// because: a browser’s push subscription, only the page takes one
// not carried: hands the server the subscription it holds for the computer’s key as it is
// because: a browser’s push subscription, only the page takes one
