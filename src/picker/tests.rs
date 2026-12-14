use super::*;
use crate::infra::project::Project;

fn profile(name: &str, title: &str, scope: &str) -> Profile {
    let projects = if scope == "project" {
        // Literal string: a Windows path has backslashes. `projects` wants an absolute path there.
        if cfg!(windows) {
            "projects = ['C:\\elsewhere']\n"
        } else {
            "projects = ['/elsewhere']\n"
        }
    } else {
        ""
    };
    Profile::parse(&format!(
        "name = \"{name}\"\ntitle = \"{title}\"\nagent = \"pi\"\nmodel = \"m/{name}\"\nscope = \"{scope}\"\n{projects}"
    ))
    .unwrap()
}

fn here() -> Project {
    Project::new("/work/app", "/work/app")
}

fn run(staff: &str) -> recent::Run {
    recent::Run {
        staff: staff.into(),
        at: "2026-12-03T10:00:00+08:00".into(),
    }
}

fn names(picker: &Picker) -> Vec<String> {
    picker
        .shown
        .iter()
        .map(|&i| picker.entries[i].name.clone())
        .collect()
}

fn sample() -> Vec<Entry> {
    let profiles = [
        profile("architect", "Architect", "global"),
        profile("fe-dev", "Frontend developer", "global"),
        profile("judge", "Judge", "global"),
        profile("pm", "Product manager", "project"),
    ];
    entries(&profiles, &here(), &[])
}

#[test]
fn recently_run_staff_come_first_newest_first() {
    let profiles = [
        profile("a", "A", "global"),
        profile("b", "B", "global"),
        profile("c", "C", "global"),
        profile("d", "D", "global"),
    ];
    // `gone` was deleted since: it does not show up.
    let recent = [run("c"), run("gone"), run("a")];
    let list = entries(&profiles, &here(), &recent);
    let order: Vec<&str> = list.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(order, ["c", "a", "b", "d"]);
    assert!(list[0].recent && list[1].recent && !list[2].recent);
}

#[test]
fn staff_outside_this_project_are_listed_but_refused_with_the_reason() {
    let list = sample();
    let pm = list.iter().find(|e| e.name == "pm").unwrap();
    assert_eq!(
        pm.refused.as_deref(),
        Some("pm is not available here: add this directory to projects in its profile.toml")
    );
    assert!(
        list.iter()
            .filter(|e| e.name != "pm")
            .all(|e| e.refused.is_none())
    );

    let mut picker = Picker::new(list);
    picker.key(Key::End, 10);
    assert_eq!(picker.key(Key::Enter, 10), Step::Stay);
    assert!(
        picker
            .notice()
            .unwrap()
            .starts_with("pm is not available here")
    );
    // The next key clears the reason.
    picker.key(Key::Up, 10);
    assert_eq!(picker.notice(), None);
}

#[test]
fn filter_matches_name_or_title_as_a_subsequence_ignoring_case() {
    let list = sample();
    let fe = &list[1];
    assert!(matches(fe, "fdv"));
    assert!(matches(fe, "FRONT"));
    assert!(matches(fe, "fe front"), "every word must match");
    assert!(!matches(fe, "fe judge"));
    assert!(matches(fe, ""));
}

#[test]
fn typing_filters_at_once_but_j_k_q_are_commands_while_browsing() {
    let mut picker = Picker::new(sample());
    assert_eq!(picker.key(Key::Char('j'), 10), Step::Stay);
    assert_eq!(picker.selected().unwrap().name, "fe-dev");
    picker.key(Key::Char('k'), 10);
    assert_eq!(picker.selected().unwrap().name, "architect");
    // Any other letter starts the filter.
    picker.key(Key::Char('p'), 10);
    assert_eq!(picker.mode(), Mode::Search);
    assert_eq!(
        names(&picker),
        ["fe-dev", "pm"],
        "p is in「Frontend develoPer」too"
    );
    picker.key(Key::Char('m'), 10);
    assert_eq!(names(&picker), ["pm"]);
    // Backspace back to an empty filter returns to browsing; in search mode j, k and q are just letters.
    picker.key(Key::Backspace, 10);
    picker.key(Key::Backspace, 10);
    assert_eq!(picker.mode(), Mode::Browse);
    assert_eq!(picker.query(), "");
    picker.key(Key::Char('/'), 10);
    picker.key(Key::Char('j'), 10);
    assert_eq!(names(&picker), ["judge"]);
    assert_eq!(picker.key(Key::Char('q'), 10), Step::Stay);
    assert_eq!(names(&picker), Vec::<String>::new());
    assert_eq!(picker.key(Key::Enter, 10), Step::Stay, "nothing selected");
}

#[test]
fn enter_runs_the_selected_staff_and_q_esc_ctrl_c_quit() {
    let mut picker = Picker::new(sample());
    picker.key(Key::Down, 10);
    assert_eq!(picker.key(Key::Enter, 10), Step::Run("fe-dev".into()));
    assert_eq!(Picker::new(sample()).key(Key::Char('q'), 10), Step::Quit);
    assert_eq!(Picker::new(sample()).key(Key::Esc, 10), Step::Quit);
    let mut searching = Picker::new(sample());
    searching.key(Key::Char('f'), 10);
    assert_eq!(searching.key(Key::Esc, 10), Step::Quit);
    assert_eq!(searching.key(Key::Interrupt, 10), Step::Quit);
}

#[test]
fn the_cursor_stays_in_range_and_scrolls_with_the_list() {
    let profiles: Vec<Profile> = (0..10)
        .map(|i| profile(&format!("s{i}"), "T", "global"))
        .collect();
    let mut picker = Picker::new(entries(&profiles, &here(), &[]));
    picker.key(Key::Up, 3);
    assert_eq!(picker.selected().unwrap().name, "s0");
    for _ in 0..4 {
        picker.key(Key::Down, 3);
    }
    assert_eq!((picker.cursor, picker.top), (4, 2));
    picker.key(Key::PageDown, 3);
    assert_eq!((picker.cursor, picker.top), (7, 5));
    picker.key(Key::End, 3);
    assert_eq!((picker.cursor, picker.top), (9, 7));
    picker.key(Key::Down, 3);
    assert_eq!(picker.cursor, 9);
    picker.key(Key::Home, 3);
    assert_eq!((picker.cursor, picker.top), (0, 0));
}

#[test]
fn render_draws_title_filter_rows_and_status_within_the_size() {
    let mut picker = Picker::new(sample());
    picker.key(Key::Down, 4);
    let screen = render(&picker, "~/app", 80, 7);
    let text: Vec<&str> = screen.lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(
        text,
        [
            "crew run · ~/app",
            "  type to filter, / to search for j, k or q",
            "  architect  Architect           pi  m/architect",
            "> fe-dev     Frontend developer  pi  m/fe-dev",
            "  judge      Judge               pi  m/judge",
            "  pm         Product manager     pi  m/pm  (not available here)",
            "4/4  ↑↓ j k move · Enter run · type or / to filter · q Esc quit",
        ]
    );
    let styles: Vec<Style> = screen.lines.iter().map(|l| l.style).collect();
    assert_eq!(styles[3], Style::Selected);
    assert_eq!(styles[5], Style::Dim);
    assert_eq!(screen.cursor, None);
}

#[test]
fn render_in_search_shows_the_query_the_cursor_and_no_match() {
    let mut picker = Picker::new(sample());
    for c in "zz".chars() {
        picker.key(Key::Char(c), 4);
    }
    let screen = render(&picker, "~/app", 40, 5);
    let text: Vec<&str> = screen.lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(text[1], "> zz");
    assert_eq!(text[2], "  no staff matches \"zz\"");
    assert_eq!(text.len(), 5);
    assert!(text[4].starts_with("0/4  "));
    assert_eq!(screen.cursor, Some((4, 1)));
}

#[test]
fn long_lines_are_cut_to_the_width_by_display_columns() {
    assert_eq!(fit("abcdef", 4), "abc…");
    assert_eq!(fit("前端工程师", 5), "前端…");
    assert_eq!(fit("ab", 4), "ab");
    let screen = render(
        &Picker::new(sample()),
        "~/a-very-long-directory-name",
        12,
        4,
    );
    assert!(screen.lines.iter().all(|l| width(&l.text) <= 12));
}
