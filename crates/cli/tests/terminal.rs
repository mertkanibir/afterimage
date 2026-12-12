//! Exercise the public executable exactly as a shell or automated client does.
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const GUEST: &str = "\
.text
_start: lui t0, 0xff
        lui t1, 0x80
        lw a0, 4(t0)
paint:  sw a0, 0(t1)
        sw a0, 8(t0)
        sw a0, 0(t0)
        addi a0, a0, 1
        sw a0, 0(t1)
        sw a0, 0(t0)
        ebreak
";

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("afterimage-cli-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let f = Self(root);
        f.put("sensor.s", GUEST);
        f
    }
    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), bytes).unwrap()
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
    fn call(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_afterimage"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let mut a = args.to_vec();
        a.push("--json");
        let output = self.call(&a);
        assert!(
            output.status.success(),
            "{a:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        serde_json::from_slice(&output.stdout).unwrap()
    }
    fn bad(&self, args: &[&str]) -> String {
        let mut a = args.to_vec();
        a.push("--json");
        let output = self.call(&a);
        assert!(!output.status.success(), "{a:?} unexpectedly succeeded");
        assert!(output.stdout.is_empty());
        let v: Value = serde_json::from_slice(&output.stderr).unwrap();
        v["error"].as_str().unwrap().to_owned()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn assemble_run_and_stop_at_real_machine_boundaries() {
    let f = Fixture::new();
    let a = f.ok(&["assemble", "sensor.s", "--out", "machine.bin"]);
    assert_eq!(a["entry"], 0);
    assert_eq!(a["bytes"], 1 << 20);
    assert_eq!(a["symbols"]["paint"], 12);
    assert_eq!(a["lines"]["12"], 5);
    assert_eq!(f.read("machine.bin").len(), 1 << 20);
    let zero = f.ok(&["run", "sensor.s", "--frames", "0", "--ram", "zero.bin"]);
    assert_eq!(zero["cursor"], 0);
    assert!(f.read("machine.bin") == f.read("zero.bin"));
    let step = f.ok(&["run", "sensor.s", "--steps", "3"]);
    let bp = f.ok(&["run", "sensor.s", "--break", "0x0c"]);
    assert_eq!(bp["hash"], step["hash"]);
    let watch = f.ok(&["run", "sensor.s", "--watch", "0x80003"]);
    assert_eq!(watch["cursor"], 4);
    let frame = f.ok(&["run", "sensor.s", "--frames", "2", "--save", "second.json"]);
    assert_eq!(frame["markers"], serde_json::json!([6, 9]));
    assert_eq!(frame["sampleCount"], 1);
    let previous = f.ok(&["replay", "second.json", "--reverse", "--watch", "0x80000"]);
    assert_eq!(previous["cursor"], 7);
    let last = f.ok(&["previous", "sensor.s", "0x80001", "--frames", "2"]);
    assert_eq!(last["event"], 8);
    assert_eq!(last["trace"][0]["id"], 8);
    assert_eq!(last["cursor"], 7);
    let replayed = f.ok(&[
        "replay",
        "second.json",
        "--at",
        "7",
        "--previous",
        "0x80001",
    ]);
    assert_eq!(replayed["cursor"], 3);
    let back = f.ok(&[
        "replay",
        "second.json",
        "--at",
        "6",
        "--reverse",
        "--steps",
        "3",
    ]);
    assert_eq!(back["hash"], step["hash"]);
    let halt = f.ok(&["replay", "second.json", "--steps", "20"]);
    assert_eq!(halt["cursor"], 10);
    assert_eq!(halt["status"], "Halted");
    let origin = f.ok(&["replay", "second.json", "--at", "0"]);
    assert_eq!(origin["hash"], zero["hash"]);
}

#[test]
fn inputs_memory_and_nested_register_edits_round_trip() {
    let f = Fixture::new();
    let original = f.ok(&["run", "sensor.s"]);
    let input = f.ok(&[
        "compare",
        "sensor.s",
        "--at",
        "2",
        "--input",
        "0xaabbccdd",
        "--name",
        "Sensor",
        "--save",
        "input.json",
        "--pcm",
        "input.pcm",
    ]);
    assert_eq!(input["branch"], 1);
    assert_eq!(input["cursor"], 7);
    assert_eq!(input["retired"], 6);
    assert_eq!(input["compare"]["changed"], 1);
    assert_eq!(input["compare"]["changedSamples"], 1);
    assert_eq!(f.read("input.pcm"), [0xdd, 0xcc]);
    let memory = f.ok(&[
        "compare", "sensor.s", "--mem", "0xff004", "--size", "2", "--value", "0xccdd", "--pixel",
        "0,0",
    ]);
    assert_eq!(memory["rgba"], serde_json::json!([221, 204, 0, 0]));
    let held = f.ok(&[
        "compare", "sensor.s", "--at", "2", "--input", "7", "--no-run",
    ]);
    assert_eq!(held["cursor"], 3);
    assert_eq!(held["retired"], 2);
    let child = f.ok(&[
        "replay",
        "input.json",
        "--branch",
        "1",
        "--at",
        "4",
        "--reg",
        "x10",
        "--value",
        "0x12345678",
        "--save",
        "third.json",
    ]);
    assert_eq!(child["branch"], 2);
    assert_eq!(child["branches"][2]["parent"], 1);
    let old = f.ok(&["replay", "third.json", "--branch", "0", "--against", "2"]);
    assert_eq!(old["hash"], original["hash"]);
    assert_eq!(old["compare"]["changed"], 1);
    let sample = f.ok(&["replay", "third.json", "--branch", "2", "--sample", "0"]);
    assert_eq!(sample["value"], 0x5678);
    let reopened = f.ok(&["replay", "third.json", "--save", "copy.json"]);
    assert_eq!(child["hash"], reopened["hash"]);
    assert_eq!(f.read("third.json"), f.read("copy.json"));
}

#[test]
fn eclipse_export_matches_all_16000_pixel_decisions() {
    let f = Fixture::new();
    let initial = f.ok(&["run", "eclipse", "--rgba", "initial.rgba"]);
    let pixel = f.ok(&[
        "pixel",
        "eclipse",
        "97",
        "78",
        "--rgba",
        "live.rgba",
        "--reference",
        "pinned.rgba",
    ]);
    assert_eq!(pixel["referenceCursor"], initial["cursor"]);
    assert_eq!(
        pixel["selection"]["writers"][0],
        pixel["cursor"].as_u64().unwrap() + 1
    );
    let original = f.read("initial.rgba");
    assert!(original == f.read("pinned.rgba"));
    assert!(original != f.read("live.rgba"));
    let related = pixel["trace"][1]["id"].to_string();
    let event = f.ok(&["trace", "eclipse", &related]);
    assert_eq!(event["trace"][0], pixel["trace"][1]);
    let repaired = f.ok(&[
        "compare",
        "eclipse",
        "--rgba",
        "after.rgba",
        "--peer-rgba",
        "before.rgba",
        "--mask",
        "mask.rgba",
        "--save",
        "case.json",
    ]);
    assert!(original == f.read("before.rgba"));
    let corrected = f.read("after.rgba");
    let mask = f.read("mask.rgba");
    assert_eq!(corrected.len(), 64000);
    assert_eq!(mask.len(), 64000);
    let mut n = 0;
    for i in (0..64000).step_by(4) {
        let changed = corrected[i..i + 4] != original[i..i + 4];
        n += u32::from(changed);
        let expected = if changed {
            [255, 195, 100, 255]
        } else {
            [13, 18, 22, 255]
        };
        assert_eq!(&mask[i..i + 4], &expected);
    }
    assert_eq!(repaired["compare"]["changed"], n);
    assert_eq!(n, 247);
    let replay = f.ok(&["replay", "case.json", "--pixel", "97,78"]);
    assert_eq!(replay["rgba"], serde_json::json!([255, 242, 173, 255]));
    assert_eq!(replay["compare"]["changed"], n);
    assert_eq!(
        replay["compare"]["changedRegisters"],
        repaired["compare"]["changedRegisters"]
    );
}

#[test]
fn audio_orbit_elf_and_benchmark_results_are_machine_readable() {
    let f = Fixture::new();
    f.put("prism.elf", include_bytes!("../../../guests/prism.elf"));
    let elf = f.ok(&["run", "prism.elf", "--full"]);
    assert_eq!(elf["guest"], "ELF");
    assert!(elf["instructions"].is_array());
    assert!(elf["memory"]["bytes"].is_array());
    let orbit = f.ok(&["compare", "orbit"]);
    assert!(orbit["compare"]["divergence"]["control"].is_number());
    let audio = f.ok(&["sample", "signal", "1792"]);
    assert_eq!(audio["value"], 8714);
    let changed = f.ok(&["compare", "signal", "--sample", "1792"]);
    assert_eq!(changed["value"], 14121);
    assert_eq!(changed["compare"]["divergence"]["sample"], 1793);
    let perf = f.ok(&["bench", "sensor.s", "--iterations", "3"]);
    assert_eq!(perf["warmup"], 1);
    assert_eq!(perf["retired"], 18);
    assert_eq!(perf["samplesNs"].as_array().unwrap().len(), 3);
    assert!(perf["medianNs"].as_u64().unwrap() <= perf["p95Ns"].as_u64().unwrap());
    assert_eq!(perf["hash"], f.ok(&["run", "sensor.s"])["hash"]);
}

#[test]
fn rejected_options_and_failed_exports_preserve_local_files() {
    let f = Fixture::new();
    f.put("saved.bin", "keep me");
    f.put("bad.s", "nop\nlw x33, 0(x1)");
    f.put("bad.elf", b"\x7fELF");
    for args in [
        vec!["run", "sensor.s", "--frames", "1", "--steps", "1"],
        vec!["run", "sensor.s", "--steps", "500001"],
        vec!["run", "sensor.s", "--steps", "1", "--steps", "2"],
        vec!["run", "sensor.s", "--steps", "--save", "saved.bin"],
        vec!["run", "sensor.s", "--watch", "0x100000"],
        vec!["run", "sensor.s", "--break", "2"],
        vec!["run", "sensor.s", "--at", "99"],
        vec![
            "run",
            "sensor.s",
            "--rgba",
            "saved.bin",
            "--save",
            "missing/dir/file.json",
        ],
        vec![
            "run",
            "sensor.s",
            "--rgba",
            "saved.bin",
            "--pcm",
            "./saved.bin",
        ],
        vec![
            "run",
            "sensor.s",
            "--rgba",
            "saved.bin",
            "--mask",
            "mask.rgba",
        ],
        vec!["assemble", "sensor.s", "--out", "./sensor.s"],
        vec!["assemble", "bad.elf", "--out", "saved.bin"],
        vec!["run", "bad.elf"],
        vec!["bench", "sensor.s", "--iterations", "0"],
        vec![
            "compare", "sensor.s", "--reg", "x0", "--value", "1", "--at", "1",
        ],
        vec![
            "compare", "sensor.s", "--reg", "x32", "--value", "1", "--at", "1",
        ],
        vec![
            "compare", "sensor.s", "--mem", "1", "--size", "2", "--value", "2",
        ],
        vec![
            "compare", "sensor.s", "--mem", "0x80", "--size", "3", "--value", "1",
        ],
        vec!["compare", "sensor.s", "--input", "1", "--value", "3"],
        vec!["compare", "sensor.s", "--input", "0x100000000"],
        vec!["compare", "sensor.s", "--input", "7", "--reg", "x2"],
        vec!["sample", "sensor.s", "5"],
        vec!["pixel", "sensor.s", "160", "0"],
        vec!["trace", "sensor.s", "0"],
        vec!["replay", "sensor.s"],
        vec!["unknown"],
    ] {
        assert!(!f.bad(&args).is_empty());
    }
    assert!(
        f.bad(&["assemble", "bad.s", "--out", "saved.bin"])
            .contains("line 2")
    );
    assert_eq!(f.read("saved.bin"), b"keep me");
    assert_eq!(f.read("sensor.s"), GUEST.as_bytes());
    assert!(!f.0.join("mask.rgba").exists());
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 4);
    let help = f.call(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout).unwrap().contains("compare"));
}

#[test]
fn staged_exports_follow_volume_filename_rules() {
    let f = Fixture::new();
    f.put("probe", "ok");
    let names_alias = f.0.join("PROBE").exists();
    let args = ["run", "sensor.s", "--rgba", "out", "--ram", "OUT"];
    if names_alias {
        assert!(f.bad(&args).contains("overwrite"));
        assert!(!f.0.join("out").exists());
    } else {
        f.ok(&args);
        assert_eq!(f.read("out").len(), 64000);
        assert_eq!(f.read("OUT").len(), 1 << 20);
    }
    assert!(!f.bad(&["run", "sensor.s", "--rgba", "absent/"]).is_empty());
    assert!(!f.0.join("absent").exists());
    assert_eq!(
        fs::read_dir(&f.0).unwrap().count(),
        if names_alias { 2 } else { 4 }
    );
}
