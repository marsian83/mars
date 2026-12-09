# A device as the webcam (`cameras/`)

The link's half of a phone or tablet camera (`../../../camera`, its CONTEXT.md has the feed socket,
the packets and the record). `Cameras` is a handle to one actor task; `features.rs` hands it
`mars.camera.state` and every camera record (before the JSON parse), `bus.rs` its three methods.
The feed is `/run/mars-camera/feed`; under `--state` only the socket named by
`MARS_LINK_CAMERA_FEED` (tests), else the camera is off. The lens picked per device and the
withheld devices are `camera.json` in the state folder (0600), written by a task beside the
actor (blocking I/O stays off it). Nothing ticks: the feed's reader and writer sleep on the
socket, and the only timer is the reconnect (1 s doubling to 30 s while connections close at
once), armed only while the feed is closed and a device has a camera to offer.
