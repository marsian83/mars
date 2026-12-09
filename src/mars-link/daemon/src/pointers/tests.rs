use zbus::zvariant::Type;

use super::*;

type WireEdges = (i32, i32, i32, i32);
type WireFold = (String, i32, i32, i32, i32, String);

#[test]
fn the_route_is_where_input_can_go_not_how_the_link_runs() {
    assert_eq!(route(true, true), Some(Route::Cable));
    assert_eq!(route(true, false), Some(Route::Cable));
    assert_eq!(route(false, true), Some(Route::Bluetooth));
    assert_eq!(route(false, false), None);
}

#[test]
fn rows_keep_the_tuple_signatures_clients_read() {
    assert_eq!(Edges::SIGNATURE, WireEdges::SIGNATURE);
    assert_eq!(FoldRow::SIGNATURE, WireFold::SIGNATURE);
    assert_eq!(
        PointerRow::SIGNATURE,
        <(
            String,
            String,
            String,
            u32,
            u32,
            u32,
            f64,
            f64,
            Vec<u32>,
            Vec<WireEdges>,
            Vec<WireFold>,
            String,
            String,
        )>::SIGNATURE
    );
    assert_eq!(
        PlaceRow::SIGNATURE,
        <(String, i32, i32, i32, i32)>::SIGNATURE
    );
    assert_eq!(
        ScreenRow::SIGNATURE,
        <(
            u32,
            u32,
            u32,
            f64,
            f64,
            Vec<u32>,
            Vec<WireEdges>,
            Vec<WireFold>
        )>::SIGNATURE
    );
    assert_eq!(
        PointerRow::SIGNATURE.to_string(),
        "(sssuuuddaua(iiii)a(siiiis)ss)"
    );
    assert_eq!(
        ScreenEntry::SIGNATURE.to_string(),
        "(s(uuuddaua(iiii)a(siiiis)))"
    );
}

#[test]
fn an_extended_screen_is_given_in_its_output_size() {
    let screen: Screen = serde_json::from_value(serde_json::json!({
        "width": 1080, "height": 2400, "rotation": 0, "density": 420,
        "corners": [96, 96, 96, 96]
    }))
    .expect("valid");
    let android = screen_row(&screen, Units::Android);
    let extended = screen_row(&screen, Units::ExtendedOutput);
    assert_eq!((android.width, android.height), (411, 914));
    assert_eq!((extended.width, extended.height), (405, 900));
    assert_eq!(extended.corners, vec![36, 36, 36, 36]);
}

#[test]
fn bluetooth_state_tells_off_unpaired_paired_and_reachable() {
    assert_eq!(BluetoothState::of(false, true, true), BluetoothState::Off);
    assert_eq!(
        BluetoothState::of(true, false, false),
        BluetoothState::Unpaired
    );
    assert_eq!(
        BluetoothState::of(true, true, false),
        BluetoothState::Paired
    );
    assert_eq!(
        BluetoothState::of(true, true, true),
        BluetoothState::Reachable
    );
    assert_eq!(BluetoothState::Off.word(), "off");
    assert_eq!(BluetoothState::Unpaired.word(), "unpaired");
    assert_eq!(BluetoothState::Paired.word(), "paired");
    assert_eq!(BluetoothState::Reachable.word(), "reachable");
}
