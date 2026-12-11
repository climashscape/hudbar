use std::fs;
use std::path::PathBuf;

pub struct HwmonTemp {
    input: PathBuf,
}

impl HwmonTemp {
    pub fn discover() -> Option<Self> {
        let entries = fs::read_dir("/sys/class/hwmon").ok()?;
        for entry in entries.flatten() {
            let dir = entry.path();
            if fs::read_to_string(dir.join("name"))
                .ok()
                .is_some_and(|name| name.trim() == "coretemp")
            {
                if let Some(input) = find_package_input(&dir) {
                    return Some(Self { input });
                }
            }
        }
        None
    }

    pub fn read(&self) -> Option<f32> {
        let raw = fs::read_to_string(&self.input).ok()?;
        let value = raw.trim().parse::<i64>().ok()?;
        Some(value as f32 / 1000.0)
    }
}

fn find_package_input(dir: &std::path::Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name()?.to_string_lossy();
        if !name.starts_with("temp") || !name.ends_with("_label") {
            continue;
        }
        if fs::read_to_string(&path)
            .ok()
            .is_some_and(|label| label.trim() == "Package id 0")
        {
            let input = path.with_file_name(name.replace("_label", "_input"));
            if input.exists() {
                return Some(input);
            }
        }
    }
    let fallback = dir.join("temp1_input");
    fallback.exists().then_some(fallback)
}
