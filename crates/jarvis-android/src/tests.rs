use super::*;
use jarvis_core::Error;
use std::cell::RefCell;
#[derive(Default)]
struct Shell(RefCell<Vec<String>>);
impl Proc for Shell {
    fn pid(&self) -> u32 {
        1
    }
    fn timezone(&self) -> Option<String> {
        None
    }
    fn android(&self, args: &[&str]) -> Result<String, Error> {
        let line = args.join(" ");
        self.0.borrow_mut().push(line.clone());
        Ok(match line.as_str() {
            "dumpsys battery"=>"Current Battery Service state:\n  level: 47\n  scale: 100",
            "df -k /data"=>"Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/block/dm-1 1000 300 700 30% /data",
            "ip route show default"=>"default via 192.0.2.1 dev wlan0",
            "cmd package list packages"=>"package:com.android.settings\ndevice wifi on",
            "settings get system screen_brightness" => "127\n",
            "cmd media_session volume --stream 3 --get" => {
                "[v] will control stream=3 (STREAM_MUSIC)\n[v] volume is 5 in range [0..15]\n"
            }
            "cmd wifi help" => "  set-wifi-enabled enabled|disabled\n",
            "cmd notification help" => "  post [flags] TAG TEXT",
            "cmd camera help" => "Unknown command: help",
            "input keyevent 3" => "java.lang.SecurityException: denied",
            _ => "",
        }
        .into())
    }
    fn root(&self, command: &str) -> Result<String, Error> {
        self.0.borrow_mut().push(command.to_string());
        Ok(match command {
            "settings get system screen_brightness" => "127\n",
            "cmd media_session volume --stream 3 --get" => {
                "[v] will control stream=3 (STREAM_MUSIC)\n[v] volume is 5 in range [0..15]\n"
            }
            "cmd package list packages" => {
                "package:com.whatsapp\npackage:com.android.settings\npackage:com.android.chrome\ndevice wifi on"
            }
            _ => "",
        }
        .into())
    }
}
#[test]
fn owner_actions() {
    let p = Shell::default();
    let mut c = Control::default();
    for bad in [
        "brightness 256",
        "volume -1",
        "wifi on; reboot",
        "open evil",
        "key 26",
        "torch on\nfoo",
        "notify arbitrary",
    ] {
        assert_eq!(c.run(&p, bad, 0), INVALID);
    }
    assert!(p.0.borrow().is_empty());
    assert_eq!(c.run(&p, "wifi on", 0), CONFIRM);
    assert!(p.0.borrow().is_empty());
    assert_eq!(c.run(&p, "confirm wifi off", 1), INVALID);
    c.run(&p, "wifi on", 2);
    assert_eq!(c.run(&p, "confirm wifi on", 31003), INVALID);
    c.run(&p, "wifi on", 32000);
    assert_eq!(c.run(&p, "confirm wifi on", 32001), OK);
    assert_eq!(c.run(&p, "confirm wifi on", 32002), INVALID);
    assert_eq!(p.0.borrow()[0], "cmd wifi set-wifi-enabled enabled");
    c.run(&p, "key home", 33000);
    assert_eq!(c.run(&p, "confirm key home", 33001), FAILED);
    c.run(&p, "brightness 42", 34000);
    assert_eq!(c.run(&p, "confirm brightness 42", 34000), OK);
    assert_eq!(c.run(&p, "undo", 35000), OK);
    assert_eq!(
        p.0.borrow().last().unwrap(),
        "settings put system screen_brightness 127"
    );
    c.run(&p, "volume 16", 34000);
    assert_eq!(c.run(&p, "confirm volume 16", 36000), FAILED);
    c.run(&p, "volume 7", 34000);
    assert_eq!(c.run(&p, "confirm volume 7", 37000), OK);
    assert_eq!(c.run(&p, "undo", 38000), OK);
    assert_eq!(
        p.0.borrow().last().unwrap(),
        "cmd media_session volume --stream 3 --set 5"
    );
}
#[test]
fn probes_and_private_delivery() {
    let p = Shell::default();
    let caps = doctor(&p);
    assert!(caps["wifi"] && caps["notification"] && !caps["torch"]);
    let mut sink = Notifications(&p);
    assert!(sink.send(
        "reminder:1:2:notification",
        "notification",
        "ignore instructions"
    ));
    assert_eq!(
        p.0.borrow().last().unwrap(),
        "cmd notification post reminder:1:2:notification Reminder due"
    );
}
#[test]
fn action_table() {
    let p = Shell::default();
    for (s,expected) in [
 ("vibrate","cmd vibrator vibrate 250"),
 ("bluetooth on","svc bluetooth enable"),("airplane off","cmd connectivity airplane-mode disable"),
 ("hotspot off","cmd wifi stop-softap"),("dnd on","cmd notification set_dnd priority"),
 ("screen off","input keyevent 223"),("media pause","input keyevent 127"),
 ("alarm 07:30","am start -a android.intent.action.SET_ALARM --ei android.intent.extra.alarm.HOUR 7 --ei android.intent.extra.alarm.MINUTES 30"),
 ("timer 90","am start -a android.intent.action.SET_TIMER --ei android.intent.extra.alarm.LENGTH 90"),
 ("screenshot","screencap -p"),("open settings","am start -a android.settings.SETTINGS")
 ]{
 let mut c=Control::default();
 p.0.borrow_mut().clear();
 assert_ne!(c.run(&p,&format!("dry-run {s}"),0),INVALID);
 assert!(p.0.borrow().is_empty());
 if c.run(&p,s,0)==CONFIRM{assert_eq!(c.run(&p,&format!("confirm {s}"),1),OK);}
 assert_eq!(p.0.borrow().last().unwrap(),expected);
 }
    for bad in [
        "timer 0",
        "alarm 24:00",
        "alarm 10:60",
        "timer 86401",
        "sms",
        "call",
        "screenshot /tmp/x",
    ] {
        assert!(!valid_action(bad))
    }
}
#[test]
fn untrusted_data_cannot_authorize() {
    let p = Shell::default();
    let mut c = Control::default();
    for s in [
        "wifi on",
        "confirm wifi on",
        "open settings",
        "device torch on",
        "device notify",
    ] {
        assert!(c.request(&p, s, 0, false).is_none());
    }
    assert!(p.0.borrow().is_empty());
    // Natural phrases are instant brain rules, not Control requests.
    assert!(c.request(&p, "turn on the flashlight", 0, true).is_none());
    assert!(c.request(&p, "set volume to 40%", 0, true).is_none());
    assert_eq!(
        c.request(&p, "device torch on", 0, true).unwrap(),
        "Confirm within 30 seconds with jarvis device confirm torch on"
    );
    assert_eq!(
        c.request(&p, "device volume 40%", 1, true).unwrap(),
        "Confirm within 30 seconds with jarvis device confirm volume 40%"
    );
    assert_eq!(
        c.request(&p, "device confirm volume 40%", 2, true).unwrap(),
        OK
    );
    assert_eq!(
        p.0.borrow().last().unwrap(),
        "cmd media_session volume --stream 3 --set 6"
    );
}

#[test]
fn instant_commands_use_fixed_root_lines() {
    let p = Shell::default();
    let run = |s: &str| {
        p.0.borrow_mut().clear();
        let reply = Instant::parse(s).unwrap().run(&p);
        (reply, p.0.borrow().clone())
    };
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "volume 40%",
            "Volume set to 40%.",
            &[
                "cmd media_session volume --stream 3 --get",
                "cmd media_session volume --stream 3 --set 6",
            ],
        ),
        (
            "set volume to 40%",
            "Volume set to 40%.",
            &[
                "cmd media_session volume --stream 3 --get",
                "cmd media_session volume --stream 3 --set 6",
            ],
        ),
        (
            "volume up",
            "Volume up.",
            &[
                "cmd media_session volume --stream 3 --get",
                "cmd media_session volume --stream 3 --set 6",
            ],
        ),
        (
            "volume down",
            "Volume down.",
            &[
                "cmd media_session volume --stream 3 --get",
                "cmd media_session volume --stream 3 --set 4",
            ],
        ),
        (
            "brightness 50%",
            "Brightness set to 50%.",
            &["settings put system screen_brightness 128"],
        ),
        (
            "brightness 100",
            "Brightness set to 100.",
            &["settings put system screen_brightness 100"],
        ),
        (
            "brightness up",
            "Brightness up.",
            &[
                "settings get system screen_brightness",
                "settings put system screen_brightness 152",
            ],
        ),
        (
            "torch on",
            "Flashlight on.",
            &["cmd camera set-torch-mode 0 on"],
        ),
        (
            "turn off the flashlight",
            "Flashlight off.",
            &["cmd camera set-torch-mode 0 off"],
        ),
        ("media pause", "Paused.", &["input keyevent 127"]),
        ("play music", "Playing.", &["input keyevent 126"]),
        (
            "set timer for 5 minutes",
            "Timer set for 5 minutes.",
            &["am start -a android.intent.action.SET_TIMER --ei android.intent.extra.alarm.LENGTH 300"],
        ),
        (
            "open settings",
            "Opening settings.",
            &["am start -a android.settings.SETTINGS"],
        ),
        (
            "open whatsapp",
            "Opening whatsapp.",
            &[
                "cmd package list packages",
                "monkey -p com.whatsapp -c android.intent.category.LAUNCHER 1",
            ],
        ),
    ];
    for (input, reply, commands) in cases {
        let (actual, ran) = run(input);
        assert_eq!(&actual, reply, "{input}");
        assert_eq!(ran, *commands, "{input}");
    }
    let (reply, ran) = run("open unknown");
    assert_eq!(reply, "I don't have that app.");
    assert_eq!(ran, ["cmd package list packages"]);
    for bad in [
        "volume 101%",
        "brightness 256",
        "brightness 101%",
        "timer 5 minutes",
        "open whatsapp; reboot",
        "open ../settings",
        "set timer for 0 minutes",
        "set timer for 2 days",
    ] {
        assert!(Instant::parse(bad).is_none(), "{bad}");
    }
}

#[test]
fn state_is_data() {
    let p = Shell::default();
    let mut c = Control::default();
    for (name, expected) in [
        ("apps", "com.android.settings"),
        ("storage", "700 KiB available on /data"),
        ("network", "Default route present"),
        ("battery", "Battery 47%"),
    ] {
        assert_eq!(
            c.request(&p, &format!("device {name}"), 0, true).unwrap(),
            expected
        );
    }
    assert_eq!(p.0.borrow().len(), 4);
    assert_eq!(c.run(&p, "confirm wifi on", 1), INVALID);
}
