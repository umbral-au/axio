//! Made-up source files and edits, the same in every run.

pub struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

// Short functions that share their blank lines, braces and some calls.
pub fn source(dice: &mut Dice, lines: usize) -> Vec<String> {
    let mut text = Vec::new();
    while text.len() < lines {
        let name = dice.below(1_000_000);
        text.push(format!("fn tide_{name}(shore: &Shore) -> usize {{\n"));
        for _ in 0..dice.below(9) + 2 {
            text.push(match dice.below(6) {
                0 => "    if shore.empty() {\n        return 0;\n    }\n".into(),
                1 => "\n".into(),
                2 => "    shore.settle();\n".into(),
                _ => format!("    let wave = shore.at({});\n", dice.below(5000)),
            });
        }
        text.push("    wave\n}\n\n".into());
    }
    let text = text.concat();
    text.split_inclusive('\n')
        .take(lines)
        .map(str::to_owned)
        .collect()
}

// Rewrites, removes, adds and moves short runs of lines all over a file.
pub fn edited(dice: &mut Dice, old: &[String], places: usize) -> Vec<String> {
    let mut new = old.to_vec();
    for _ in 0..places {
        let at = dice.below(new.len() - 40);
        let run = at..at + dice.below(12) + 1;
        match dice.below(5) {
            0 => drop(new.drain(run)),
            1 => {
                let lines = source(dice, run.len());
                new.splice(at..at, lines);
            }
            2 => {
                let moved: Vec<_> = new.drain(run).collect();
                let to = dice.below(new.len());
                new.splice(to..to, moved);
            }
            _ => {
                for line in &mut new[run] {
                    *line = line.replace("wave", "swell");
                }
            }
        }
    }
    new
}
