use crate::qa_support::*;
use nuzky_engine::capture::{FileDate, capture, file_date};

/// An iPhone keeps the local time with its offset and the place in QuickTime tags; MP4's creation
/// time is UTC. Nuzky reads them as ffprobe does.
#[test]
fn phone_video_tells_when_and_where_it_was_recorded() {
    let d = dir("capture-phone");
    let iphone = d.join("iphone.mov");
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=160x90:r=25:d=0.2",
            "-c:v",
            "libx264",
            "-movflags",
            "use_metadata_tags",
            "-metadata",
            "com.apple.quicktime.creationdate=2024-05-12T14:03:22+0200",
            "-metadata",
            "com.apple.quicktime.location.ISO6709=+50.0755+014.4378+250.000/",
            "-metadata",
            "com.apple.quicktime.location.accuracy.horizontal=4.7",
            "-metadata",
            "com.apple.quicktime.make=Apple",
            "-metadata",
            "com.apple.quicktime.model=iPhone 15 Pro",
            "-metadata",
            "creation_time=2024-05-12T12:03:22.000000Z",
        ],
        &iphone,
    );
    let tags = &info(&iphone)["format"]["tags"];
    assert_eq!(tags["com.apple.quicktime.creationdate"], "2024-05-12T14:03:22+0200");
    assert_eq!(tags["com.apple.quicktime.location.ISO6709"], "+50.0755+014.4378+250.000/");
    let c = capture(&iphone).unwrap();
    assert_eq!(c.recorded_at.as_deref(), Some("2024-05-12T14:03:22+02:00"));
    assert_eq!(c.time_basis, Some("local"));
    let at = c.location.unwrap();
    assert_eq!((at.latitude, at.longitude, at.altitude_m, at.accuracy_m), (50.0755, 14.4378, Some(250.0), Some(4.7)));
    assert_eq!(c.device.as_deref(), Some("Apple iPhone 15 Pro"));

    assert_eq!(file_date(&iphone, false), Some(FileDate::Recorded("2024-05-12T14:03:22+02:00".into())));

    // An Android phone: only the UTC creation time and the ©xyz place.
    let android = d.join("android.mp4");
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=160x90:r=25:d=0.2",
            "-c:v",
            "libx264",
            "-metadata",
            "creation_time=2025-01-02T08:15:00.000000Z",
            "-metadata",
            "location=-33.8688+151.2093/",
        ],
        &android,
    );
    let tags = &info(&android)["format"]["tags"];
    assert_eq!(tags["location"], "-33.8688+151.2093/");
    let c = capture(&android).unwrap();
    assert_eq!(c.recorded_at.as_deref(), Some("2025-01-02T08:15:00Z"));
    assert_eq!(c.time_basis, Some("utc"));
    let at = c.location.unwrap();
    assert_eq!((at.latitude, at.longitude, at.altitude_m), (-33.8688, 151.2093, None));

    // A file that says nothing gets nothing, not the date it was copied.
    let bare = d.join("bare.mp4");
    ff(&["-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=0.2", "-c:v", "libx264", "-map_metadata", "-1"], &bare);
    assert_eq!(capture(&bare).unwrap(), Default::default());
}
