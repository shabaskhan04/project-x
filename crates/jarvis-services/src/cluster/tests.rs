use super::*;
#[test]
fn placement_and_partition() {
    let mut h = Health {
        free_kb: 500000,
        temp: Some(350),
        battery: Some(80),
        load: 0.,
        models: [(Role::Chat, 200000)].into(),
        eligible: true,
        tier2_eligible: false,
    };
    let mut cost = Cost::default();
    assert!(!cost.choose(&h, Role::Chat, 100, true));
    assert!(cost.choose(&h, Role::Chat, 100, false));
    assert!(!cost.choose(&h, Role::Embed, 100, false));
    h.free_kb = 210000;
    assert!(!cost.choose(&h, Role::Chat, 100, false));
    h.free_kb = 500000;
    h.temp = Some(410);
    assert!(!cost.choose(&h, Role::Chat, 100, false));
    h.temp = Some(350);
    h.battery = None;
    assert!(!cost.choose(&h, Role::Chat, 100, false));
    h.battery = Some(80);
    cost.local.record(100., 100);
    cost.remote.record(30., 100);
    assert!(cost.choose(&h, Role::Chat, 100, true));
}
#[test]
fn sensitive_skips_network_and_uses_local_service() {
    let mut m = crate::tests::manager();
    m.services.get_mut(&Role::Embed).unwrap().spec.offload = true;
    let mut cluster = Cluster::new(Peer::new("127.0.0.1:1".parse().unwrap()));
    let mut calls = 0;
    cluster
        .call(&mut m, Role::Embed, Policy::Sensitive, 1, |ep| {
            calls += 1;
            assert!(ep.net.healthy(ep.spec));
            Ok(())
        })
        .unwrap();
    assert_eq!(calls, 1);
}
#[test]
fn pairing_expiry_and_replay() {
    let mut invite = Invite::new(b"12345678901234567890123456789012".to_vec(), 0).unwrap();
    assert!(!invite.accept(b"bad", 1));
    assert!(invite.accept(b"12345678901234567890123456789012", 299999));
    assert!(!invite.accept(b"12345678901234567890123456789012", 299999));
    let mut invite = Invite::new(vec![1; 32], 0).unwrap();
    assert!(!invite.accept(&[1; 32], 300000));
}
