//! What the native windows share: the wire to the server, what the server said, and the logic of each place. No user
//! interface here.

pub mod composer;
pub mod diff;
pub mod graph;
pub mod link;
pub mod link_web;
pub mod list;
pub mod modview;
pub mod picture;
pub mod search;
pub mod state;
pub mod terminal;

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
