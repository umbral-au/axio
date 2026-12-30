use super::*;

impl Picker {
    pub(super) fn changes(owner: usize, snapshot: &changes::Snapshot) -> Self {
        let mut picker = Self {
            changed_lines: true,
            rows: Rows {
                partial: snapshot.truncated,
                ..Default::default()
            },
            ..Default::default()
        };
        'files: for file in &snapshot.files {
            picker.partial |= file.pages.held();
            for row in file.readable() {
                let (Some(content), Some(line)) = (row.text.strip_prefix('+'), row.new) else {
                    continue;
                };
                if picker.entries.len() == 1000 {
                    picker.partial = true;
                    break 'files;
                }
                if let Some(at) = file.location(line) {
                    let preview = content.trim().chars().take(160).collect::<String>();
                    picker.entries.push(Entry::new(
                        format!("{}:{line}  {preview}", file.path),
                        "",
                        Command::Changes(changes::Command::Open(owner, at)),
                    ));
                }
            }
        }
        picker.search("");
        picker
    }
}
