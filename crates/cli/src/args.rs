//! Minimal argument reader. Consume each option exactly once, then reject any
//! extras before exporting a file. Negative immediates belong in guest source.
use crate::Result;
use std::collections::{BTreeMap, VecDeque};

pub fn number(s: &str) -> Result<usize> {
    if let Some(s) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        usize::from_str_radix(s, 16)
    } else {
        s.parse()
    }
    .map_err(|_| format!("Expected a nonnegative integer, got {s:?}"))
}

pub struct Args {
    positional: VecDeque<String>,
    options: BTreeMap<String, String>,
}

impl Args {
    pub fn parse(tokens: Vec<String>) -> Result<Self> {
        let mut positional = VecDeque::new();
        let mut options = BTreeMap::new();
        let mut args = tokens.into_iter();
        while let Some(s) = args.next() {
            if s == "--" {
                positional.extend(args);
                break;
            }
            if !s.starts_with("--") {
                positional.push_back(s);
                continue;
            }
            if options.contains_key(&s) {
                return Err(format!("Duplicate option {s}"));
            }
            let value = match s.as_str() {
                "--json" | "--full" | "--reverse" | "--no-run" => String::new(),
                _ => args
                    .next()
                    .filter(|v| !v.starts_with("--") && !v.is_empty())
                    .ok_or_else(|| format!("Missing value for {s}"))?,
            };
            options.insert(s, value);
        }
        Ok(Self {
            positional,
            options,
        })
    }
    pub fn next(&mut self, label: &str) -> Result<String> {
        self.positional
            .pop_front()
            .ok_or_else(|| format!("Expected {label}. Run afterimage --help"))
    }
    pub fn take(&mut self, key: &str) -> Option<String> {
        self.options.remove(key)
    }
    pub fn num(&mut self, key: &str) -> Result<Option<usize>> {
        self.take(key).as_deref().map(number).transpose()
    }
    pub fn word(&mut self, key: &str) -> Result<Option<u32>> {
        self.num(key)?
            .map(|v| u32::try_from(v).map_err(|_| format!("{key} must fit in 32 bits")))
            .transpose()
    }
    pub fn done(self) -> Result<()> {
        if let Some(key) = self.options.keys().next() {
            return Err(format!("Unexpected option {key}"));
        }
        if let Some(extra) = self.positional.front() {
            return Err(format!("Unexpected argument {extra:?}"));
        }
        Ok(())
    }
}
