//! Small system calls on Linux through the usual command-line tools (std only): the volume keys
//! and the master volume through `pactl` (PulseAudio / PipeWire). `LEMMA_PACTL` can name another
//! program (the tests do).

use std::process::Command;

fn pactl() -> String {
    std::env::var("LEMMA_PACTL").unwrap_or_else(|_| "pactl".into())
}

/// One volume key press, in percent.
const STEP: i32 = 5;

/// "Volume: front-left: 41943 /  64% / -11.84 dB, front-right: ..." -> 0.64.
pub fn parse_volume(text: &str) -> Option<f32> {
    let pct = text.split('%').next()?;
    let digits: String = pct
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let n: f32 = digits.parse().ok()?;
    Some((n / 100.0).clamp(0.0, 1.5))
}

pub fn volume() -> Option<f32> {
    let out = Command::new(pactl())
        .args(["get-sink-volume", "@DEFAULT_SINK@"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| parse_volume(&String::from_utf8_lossy(&out.stdout)))
        .flatten()
}

fn set_arg(level: f32) -> String {
    format!("{}%", (level.clamp(0.0, 1.0) * 100.0).round() as i32)
}

pub fn set_volume(level: f32) {
    let _ = Command::new(pactl())
        .args(["set-sink-volume", "@DEFAULT_SINK@", &set_arg(level)])
        .status();
}

fn step_arg(steps: i32) -> String {
    format!("{:+}%", steps * STEP)
}

/// Change the volume by `steps` key presses (negative = down).
pub fn volume_keys(steps: i32) {
    if steps == 0 {
        return;
    }
    let _ = Command::new(pactl())
        .args(["set-sink-volume", "@DEFAULT_SINK@", &step_arg(steps)])
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pactl_output_is_read() {
        assert_eq!(
            parse_volume("Volume: front-left: 41943 /  64% / -11.84 dB,   front-right: 41943 /  64% / -11.84 dB"),
            Some(0.64)
        );
        assert_eq!(parse_volume("Volume: mono: 65536 / 100% / 0.00 dB"), Some(1.0));
        assert_eq!(parse_volume("no percent here"), None);
    }

    #[test]
    fn arguments_for_pactl() {
        assert_eq!(set_arg(0.5), "50%");
        assert_eq!(set_arg(2.0), "100%");
        assert_eq!(step_arg(2), "+10%");
        assert_eq!(step_arg(-1), "-5%");
    }

    #[test]
    fn a_fake_pactl_gets_the_calls() {
        let dir = std::env::temp_dir().join(format!("lemma-pactl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("calls.txt");
        let script = dir.join("pactl");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$@\" >> {}\nif [ \"$1\" = get-sink-volume ]; then echo 'Volume: front-left: 1 / 30% / 0 dB'; fi\n",
                log.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("LEMMA_PACTL", &script);
        assert_eq!(volume(), Some(0.3));
        set_volume(0.6);
        volume_keys(-2);
        volume_keys(0);
        let calls = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            calls,
            "get-sink-volume @DEFAULT_SINK@\nset-sink-volume @DEFAULT_SINK@ 60%\nset-sink-volume @DEFAULT_SINK@ -10%\n"
        );
        std::env::remove_var("LEMMA_PACTL");
    }
}
