//! `crew report-to` / `crew doing`：改在岗实例的汇报对象与「在干什么」（PLAN §4.33）。
//! 参数 → `crew::launch::relation` → 输出。

use crew::launch::relation::Relabeled;

pub fn report_to(instance: &str, target: &str, json: bool) -> crew::Result<()> {
    let home = crew::infra::home::CrewHome::from_env()?;
    emit(
        &crew::launch::relation::report_to(&home, instance, target)?,
        json,
    )
}

pub fn doing(instance: &str, text: &str, json: bool) -> crew::Result<()> {
    emit(&crew::launch::relation::doing(instance, text)?, json)
}

fn emit(done: &Relabeled, json: bool) -> crew::Result<()> {
    for warning in &done.warnings {
        eprintln!("{warning}");
    }
    if json {
        return super::print_json(&done.json());
    }
    if done.value.is_empty() {
        println!("{} ({}): {} removed", done.instance, done.address, done.key);
    } else {
        println!(
            "{} ({}): {}={}",
            done.instance, done.address, done.key, done.value
        );
    }
    if done.notified == Some(true) {
        eprintln!("crew: told {} with hc send", done.instance);
    }
    Ok(())
}
