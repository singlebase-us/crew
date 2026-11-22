pub fn run() -> crew::Result<()> {
    println!("pi\tsystem prompt, fixed skills, runtime prompt/tool changes (extension)");
    println!("claude\tsystem prompt, fixed skills (plugin dir)");
    println!("codex\tsystem prompt only; no fixed skills");
    Ok(())
}
