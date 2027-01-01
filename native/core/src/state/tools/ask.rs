//! What is typed in the field of the tools (`src/state/tool-ask.ts`).

use super::ShownTool;
use crate::rules::custom_command::parse_custom_command;
use crate::rules::js;
use crate::rules::search::fold;
use crate::rules::tools::{TOOLS, server_url};

/// What it leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolAsk {
    /// a tool to open, by its key
    Tool(String),
    /// a server to add, with what is known of it
    Address {
        name: String,
        url: String,
    },
    Command {
        name: String,
        command: String,
    },
    Search(String),
}

const RUNNERS: [&str; 11] = ["npx", "bunx", "uvx", "uv", "node", "bun", "deno", "pnpm", "python", "python3", "docker"];
const NOT_A_NAME: [&str; 11] = ["run", "exec", "dlx", "tool", "x", "mcp", "server", "www", "api", "app", "com"];

fn plain(words: &str) -> Vec<String> {
    fold(words).folded.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).map(str::to_owned).collect()
}

fn named<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts.flat_map(plain).find(|part| !NOT_A_NAME.contains(&part.as_str())).unwrap_or_default()
}

fn host_of(url: &str) -> &str {
    url.split_once("://").map_or(url, |(_, rest)| rest).split(['/', '?']).next().unwrap_or_default()
}

fn command_name(args: &[String]) -> String {
    let wanted = args.iter().find(|arg| !arg.starts_with('-') && !NOT_A_NAME.contains(&arg.as_str())).map(String::as_str).unwrap_or_default();
    let unversioned = wanted.rfind('@').filter(|at| *at > 0 && !wanted[*at..].contains('/')).map_or(wanted, |at| &wanted[..at]);
    named(unversioned.rsplit('/'))
}

/// `installed`: those of the page, the user's own servers among them.
pub fn tool_ask(asked: &str, installed: &[ShownTool]) -> ToolAsk {
    let query = js::trim(asked);
    if let Some(url) = query.split(js::is_space).find_map(server_url) {
        let host = host_of(&url);
        return match TOOLS.iter().find(|tool| tool.url.is_some_and(|known| host_of(known) == host)) {
            Some(known) => ToolAsk::Tool(known.id.to_owned()),
            None => ToolAsk::Address { name: named(host.split(':').next().unwrap_or_default().split('.')), url: url.clone() },
        };
    }
    if let Some(command) = parse_custom_command(query).ok().filter(|command| !command.args.is_empty() && RUNNERS.contains(&command.program.as_str())) {
        return ToolAsk::Command { name: command_name(&command.args), command: query.to_owned() };
    }
    let words = plain(query);
    let said = format!(" {} ", words.join(" "));
    let own = installed.iter().filter(|one| one.tool.is_none()).map(|one| (one.key.clone(), vec![one.name().to_owned()]));
    let known = TOOLS.iter().map(|tool| {
        let names = [tool.id, tool.name.fr, tool.name.en].into_iter().chain(tool.mentions.iter().map(|mention| mention.name));
        (tool.id.to_owned(), names.map(str::to_owned).collect())
    });
    let all: Vec<(String, Vec<String>)> = own.chain(known).map(|(key, names): (String, Vec<String>)| (key, names.iter().map(|name| plain(name).join(" ")).collect())).collect();
    if let Some((key, _)) = all.iter().find(|(_, names)| names.iter().any(|name| !name.is_empty() && said.contains(&format!(" {name} ")))) {
        return ToolAsk::Tool(key.clone());
    }
    let begun: Vec<&String> = match &words[..] {
        [word] => all.iter().filter(|(_, names)| names.iter().any(|name| name.starts_with(word))).map(|(key, _)| key).collect(),
        _ => vec![],
    };
    if let [key] = begun[..] { ToolAsk::Tool(key.clone()) } else { ToolAsk::Search(query.to_owned()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ToolServer;

    fn asks(asked: &str) -> ToolAsk {
        let server = ToolServer { name: "my-shop".to_owned(), ..ToolServer::default() };
        tool_ask(asked, &[ShownTool { key: "server:my-shop".to_owned(), tool: None, server: Some(&server), connected: None }])
    }

    #[test]
    fn a_tool_is_found_by_its_name_in_a_sentence_or_begun() {
        for asked in ["Stripe", "Connecte Stripe", "strip"] {
            assert_eq!(asks(asked), ToolAsk::Tool("stripe".to_owned()));
        }
        assert_eq!(asks("les tickets Jira"), ToolAsk::Tool("atlassian".to_owned()));
        assert_eq!(asks("my-shop"), ToolAsk::Tool("server:my-shop".to_owned()));
    }

    #[test]
    fn an_address_is_a_server_to_add_or_the_tool_it_is_the_one_of() {
        assert_eq!(asks("ajoute https://mcp.example.com/mcp"), ToolAsk::Address { name: "example".to_owned(), url: "https://mcp.example.com/mcp".to_owned() });
        assert_eq!(asks("https://mcp.notion.com/mcp"), ToolAsk::Tool("notion".to_owned()));
    }

    #[test]
    fn a_command_is_a_server_to_add_named_by_its_package() {
        for (command, name) in
            [("npx @playwright/mcp@latest", "playwright"), ("KEY=a npx -y weather-server", "weather"), ("docker run -i acme/stock", "stock"), ("uvx mcp-server-git", "git")]
        {
            assert_eq!(asks(command), ToolAsk::Command { name: name.to_owned(), command: command.to_owned() });
        }
    }

    #[test]
    fn the_rest_is_looked_for() {
        for query in ["Trello", "s", "node"] {
            assert_eq!(asks(&format!(" {query} ")), ToolAsk::Search(query.to_owned()));
        }
    }
}
