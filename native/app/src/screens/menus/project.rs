//! Project choices.

use atrium_core::state::list::projects::{Project, active_project, projects_of};
use atrium_core::words::t;
use rune::{El, el};

use super::{Item, MenuItems, menu_under};
use crate::Atrium;
use crate::icons;
use crate::kit::{Button, Tone, icon_button};
use crate::theme::Theme;

/// The projects of the sessions, in the order and with the names the header gives them.
fn projects(app: &Atrium) -> Vec<Project> {
    projects_of(app.state.sessions(), app.state.store.seen(), &app.state.teams.pipelines().runs, |id| app.state.store.machine(id).map(|machine| machine.listed.name.as_str()))
}

/// The tick of the one chosen comes before its name, and the others keep its place.
fn tick(on: bool) -> El {
    if on { icons::check() } else { el() }
}

/// The localized choices, or none when the web component would not be shown.
fn menu(projects: &[Project], picked: &str) -> Option<MenuItems> {
    if projects.len() < 2 {
        return None;
    }
    let words = &t().common.header;
    let picked = active_project(projects, picked);
    let total = projects.iter().map(|project| project.count).sum::<usize>();
    let mut menu = MenuItems::new(words.projects).item(
        Item::new(words.all_projects)
            .key("all")
            .badge(total.to_string())
            .icon(tick(picked.is_empty()))
            .radio(picked.is_empty())
            .on_select(|app: &mut Atrium, tx| app.act(tx, |desk| desk.set_project(""))),
    );
    for project in projects {
        let folder = project.folder.clone();
        menu = menu.item(
            Item::new(project.name.clone())
                .key(project.folder.clone())
                .badge(project.count.to_string())
                .waits(project.waiting)
                .icon(tick(picked == project.folder))
                .help((words.project_title)(&project.path, project.waiting))
                .radio(picked == project.folder)
                .on_select(move |app: &mut Atrium, tx| app.act(tx, |desk| desk.set_project(&folder))),
        );
    }
    Some(menu)
}

fn items(app: &Atrium) -> MenuItems {
    let found = projects(app);
    menu(&found, &app.state.desk.ui().project).unwrap_or_else(|| MenuItems::new(t().common.header.projects))
}

/// The header button and its menu, or none with fewer than two projects.
pub fn under(app: &Atrium, theme: &Theme) -> Option<El> {
    let found = projects(app);
    if found.len() < 2 {
        return None;
    }
    let words = &t().common.header;
    let picked = active_project(&found, &app.state.desk.ui().project);
    let shown = found.iter().find(|project| project.folder == picked);
    let waiting = found.iter().any(|project| project.waiting && project.folder != picked);
    let title = shown.map_or_else(|| words.projects.to_owned(), |project| project.name.clone());
    let tone = if shown.is_some() { Tone::Secondary } else { Tone::Quiet };
    let mut button = match shown {
        Some(project) => Button::new("project-button", project.name.clone()).icon(icons::folder()),
        None => icon_button("project-button", words.projects, icons::folder()),
    }
    .small()
    .tone(tone);
    if waiting {
        button = button.after(el().size(6.0, 6.0).radius(3.0).fill(theme.colors.permission));
    }
    let trigger = button.build(theme).label(words.projects).help(title);
    Some(menu_under("project", trigger, items))
}

#[cfg(test)]
mod tests {
    use atrium_core::net::link::News;
    use atrium_core::protocol;
    use atrium_core::state::list::projects::Project;
    use atrium_core::words::t;
    use rune::{Cx, El, Env, Runtime, col, el};
    use serde_json::{Value, json};

    use super::{menu, projects, under};
    use crate::Atrium;
    use crate::screens::menus::{Entry, Item, MenuItems};
    use crate::testing::nowhere;

    fn project(folder: &str, name: &str, count: usize, waiting: bool) -> Project {
        Project { folder: folder.to_owned(), path: folder.to_owned(), machine: None, name: name.to_owned(), count, waiting }
    }

    fn rows(menu: MenuItems) -> Vec<Item> {
        menu.entries
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Item(item) => Some(*item),
                _ => None,
            })
            .collect()
    }

    fn session(id: &str, cwd: &str, more: Value) -> Value {
        let mut session = json!({ "id": id, "cwd": cwd, "state": "wait", "turns": 0, "createdAt": 0 });
        for (key, value) in more.as_object().expect("an object") {
            session[key] = value.clone();
        }
        session
    }

    fn app_with(sessions: Vec<Value>) -> Atrium {
        let (outbox, news) = nowhere();
        let mut app = Atrium::new(outbox, news, None, None);
        let hello = protocol::parse(&json!({ "t": "hello", "sessions": sessions }).to_string()).expect("a hello message");
        app.state.hear(&hello);
        app
    }

    #[test]
    fn no_menu_is_offered_with_fewer_than_two_projects() {
        assert!(menu(&[], "").is_none());
        assert!(menu(&[project("/code/app", "app", 1, false)], "/code/app").is_none());

        let one = app_with(vec![session("a", "/code/app", json!({}))]);
        assert!(under(&one, &one.look.theme).is_none());
        let two = app_with(vec![session("a", "/code/app", json!({})), session("b", "/code/blog", json!({}))]);
        assert!(under(&two, &two.look.theme).is_some());
    }

    #[test]
    fn shared_projects_keep_their_order_duplicate_names_counts_and_waiting_flags() {
        let app = app_with(vec![
            session("a", "/web/app", json!({})),
            session("b", "/mobile/app", json!({ "state": "perm", "permissions": [{}] })),
            session("c", "/code/blog", json!({})),
            session("d", "/web/app", json!({})),
        ]);
        let found = projects(&app);
        let actual: Vec<(&str, usize, bool)> = found.iter().map(|project| (project.name.as_str(), project.count, project.waiting)).collect();
        assert_eq!(actual, [("blog", 1, false), ("mobile/app", 1, true), ("web/app", 2, false)]);
    }

    #[test]
    fn all_comes_first_then_projects_with_total_counts_radio_state_and_localized_help() {
        let found = vec![project("/code/blog", "blog", 2, false), project("/mobile/app", "mobile/app", 1, true), project("/web/app", "web/app", 3, false)];
        let words = &t().common.header;
        let menu = menu(&found, "/web/app").expect("the project menu");
        assert_eq!(menu.label, words.projects);
        let rows = rows(menu);
        let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, [words.all_projects, "blog", "mobile/app", "web/app"]);
        let badges: Vec<&str> = rows.iter().map(|row| row.badge.as_deref().expect("a count")).collect();
        assert_eq!(badges, ["6", "2", "1", "3"]);
        let checked: Vec<Option<bool>> = rows.iter().map(|row| row.checked).collect();
        assert_eq!(checked, [Some(false), Some(false), Some(false), Some(true)]);
        assert!(rows.iter().all(|row| row.radio));
        assert_eq!(rows[2].help.as_deref(), Some((words.project_title)("/mobile/app", true).as_str()));
        assert_eq!(rows[1].help.as_deref(), Some((words.project_title)("/code/blog", false).as_str()));
    }

    fn body(app: &Atrium, _: &mut Cx<Atrium>) -> El {
        col().w_full().h_full().children(under(app, &app.look.theme)).child(el().key("rest"))
    }

    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        crate::frame(body, app, cx)
    }

    fn runtime(sessions: Vec<Value>) -> Runtime<Atrium> {
        let (outbox, news) = nowhere();
        let mut rt = Runtime::new(Atrium::new(outbox, news, None, None), view, (400.0, 300.0), Env::new(true, 1.0));
        let hello = protocol::parse(&json!({ "t": "hello", "sessions": sessions }).to_string()).expect("a hello message");
        rt.update(|app, tx| app.hear(News::Message(Box::new(hello)), tx));
        rt.frame(0.0);
        rt.settle_all();
        rt
    }

    fn click(rt: &mut Runtime<Atrium>, key: &str) {
        rt.click(key);
        rt.update(|app, tx| {
            crate::poll(app, 1.0, tx);
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }

    fn sessions() -> Vec<Value> {
        vec![session("a", "/code/blog", json!({})), session("b", "/mobile/app", json!({})), session("c", "/web/app", json!({}))]
    }

    #[test]
    fn picking_a_project_sets_the_desk_filter_and_closes_the_menu() {
        let mut rt = runtime(sessions());
        click(&mut rt, "project-trigger");
        assert!(rt.state.menus.is_open());
        click(&mut rt, "/mobile/app");
        assert_eq!(rt.state.state.desk.ui().project, "/mobile/app");
        assert!(!rt.state.menus.is_open());
    }

    #[test]
    fn picking_all_clears_the_desk_filter() {
        let mut rt = runtime(sessions());
        rt.update(|app, tx| app.act(tx, |desk| desk.set_project("/web/app")));
        rt.frame(1.0 / 60.0);
        click(&mut rt, "project-trigger");
        click(&mut rt, "all");
        assert_eq!(rt.state.state.desk.ui().project, "");
        assert!(!rt.state.menus.is_open());
    }

    #[test]
    fn removing_the_second_project_closes_the_open_menu() {
        let mut rt = runtime(sessions());
        click(&mut rt, "project-trigger");
        assert!(rt.state.menus.is_open());
        let hello = protocol::parse(&json!({ "t": "hello", "sessions": [session("a", "/code/blog", json!({}))] }).to_string()).expect("a hello message");
        rt.update(|app, tx| app.hear(News::Message(Box::new(hello)), tx));
        for _ in 0..3 {
            rt.update(|app, tx| {
                crate::poll(app, 1.0, tx);
            });
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
        assert!(!rt.state.menus.is_open());
        assert!(rt.presented("project-menu").is_none());
    }
}
