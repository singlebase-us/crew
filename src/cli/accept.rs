use crew::launch::accept::Accepted;
use std::path::Path;

pub fn run(address: &str, report: &Path, json: bool) -> crew::Result<()> {
    let accepted = crew::launch::accept::accept(address, report)?;
    emit(&accepted, json)?;
    // label 打了，结论不是 PASS 时用退出码 1 让调用方停下：不能当 PASS 合并。
    match accepted.not_pass_error() {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

fn emit(accepted: &Accepted, json: bool) -> crew::Result<()> {
    if json {
        let value = accepted.json();
        let text = serde_json::to_string_pretty(&value).map_err(crew::view::json_error)?;
        println!("{text}");
        return Ok(());
    }
    let verdict = accepted.verdict().as_str();
    let mark = if accepted.is_pass() {
        verdict.to_owned()
    } else {
        format!("{verdict} (NOT PASS, do not merge as PASS)")
    };
    println!(
        "accepted {} (staff {}): {mark}",
        accepted.address, accepted.staff
    );
    for item in &accepted.report.unverified {
        println!("unverified: {item}");
    }
    let labels: Vec<String> = accepted
        .labels
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    println!("labels: {}", labels.join(" "));
    println!("instance {} left running", accepted.address);
    Ok(())
}
