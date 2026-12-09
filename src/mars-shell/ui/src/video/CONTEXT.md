# src/video: a call's video, GIFs, and the camera preview

mars-inbox (src/mars-inbox/src/whatsapp/video.rs) writes each picture of a call as Annex-B H.264
into a FIFO of its own under `$XDG_RUNTIME_DIR/mars-inbox/<account>/` (`video_in`, `video_out`,
a group's `pictures`). `VideoFeed` shows one of them; `VideoStream` decodes it; `VideoNode` holds the
frames the scene graph draws.

## The pipe

- The writer opens the FIFO non-blocking and drops frames while nobody reads (ENXIO). A reader
  that opens is given a keyframe first (the daemon asks the far side for one), so stopping a
  decoder when its picture is hidden and starting it again later is cheap.
- The FIFO is opened read-write: there is always a writer (us), so the stream
  never ends while the daemon's side closes and opens again. Hence no EOS; a decoder error starts
  it again after `kRetryAfterError`.
- The daemon makes the FIFO when the picture starts, maybe after the path is in `inbox.call`: a
  missing one is waited for with a watch on its folder, not a timer.
- Never two readers on one FIFO: the bytes would be split between them. The call card reads each
  path in one item at a time.

## Decoding

- With VA-API (`vah264dec` and `vapostproc`), the GPU decodes and `vapostproc` turns the frame
  and converts it to RGB, handing over dmabufs: no pixel passes through the CPU. The RGB formats
  and their modifier come from `vapostproc`'s own pad template (this GPU offers only tiled
  `XB24`/`AB24`/`AR24`, never linear), picked at run time rather than written down.
- Without VA-API (the plugin missing), `decodebin` finds a software decoder and `videoconvert`
  gives RGBx in memory; that path uploads one texture per frame.
- `appsink` keeps one frame (`max-buffers=1 drop=true`, no clock): a late frame is dropped, never
  queued. `VideoStream` keeps one more slot that a newer frame replaces.
- Turns: WhatsApp counts quarter turns counterclockwise (`turned` 1 is `90l`), not as the usual
  rotation bits; yourself is mirrored, a shared screen is not.

## Frames on the GPU

- The dmabufs come from vapostproc's small pool and are used again and again, so each one is
  imported once (`DmabufTextures`, the overview's) under its inode, and later frames reuse that
  texture. Over `kMostPooledFrames` distinct buffers (a new pool after renegotiating), the cache
  is emptied and starts again.
- `VideoNode` keeps the frame drawn and the one before it, so the decoder never writes into a
  buffer the last frame may still be reading; a sample goes back to the pool when it falls off.
- Drawn with the overview's `PictureMaterial`: rounded corners, and averaging when shrunk. `fill`
  crops (a tile, yourself); otherwise the whole picture is shown inside the item.

## Files (a GIF sent as a video)

- WhatsApp and Telegram send a GIF as a silent H.264 MP4, played in a chat's bubble and the
  photo viewer through the same `VideoFeed`: a source that is a regular file (not a FIFO) is
  read with `filesrc ! decodebin` (decodebin picks `vah264dec`, its rank is above the software
  decoders), paced by the clock (`appsink sync=true`), and played again from the start at its
  end (a flushing seek on EOS): it loops, with no sound. A FIFO has no end and no clock.
- `paused` holds the pipeline in PAUSED: the first frame still comes (the preroll, handed over
  like any frame), so a GIF out of sight shows a sharp still and costs nothing more. A failed
  file is not tried again (a FIFO is, after `kRetryAfterError`).
- A feed stops whenever its window is hidden, not only when the item is.
- A real `.gif` file is no video: GStreamer has no GIF decoder here; Qt's `AnimatedImage` plays
  those (design `RoundImage.animated`, the viewer's `ViewerPicture`).

## The camera preview (source `camera:KEY`)

- Settings > Camera and the Inbox's viewfinder show the preview of one camera, KEY being its
  camera key (`camera.selected`). While the feed plays, `CameraWant` holds a connection to the
  camera service's `/run/mars-camera/control`, sends `preview\tKEY` and is answered
  `preview\tPATH`; the camera stays live and counts as in use while that connection is open, so
  it runs exactly as long as the preview is shown (the feed stops when hidden, like every feed).
- The service's folder comes and goes with it: `/run/mars-camera` is watched while it exists,
  else `/run` (for the folder to come), so a service that starts or restarts later is reached
  again. A connection refused, closed before any answer (the service refusing this user: an
  inactive session, too many clients) or answered `err` is tried again on a timer, 1 s doubling
  to 30 s, and folder changes don't cut that wait short, except the control socket appearing,
  which stops the wait, resets it and connects at once; an answered preview resets it. Each
  ending withdraws the picture.
- The frames come over `shmsrc` from the stream's `shmsink` at PATH (a socket the service made
  for this connection, readable by this user only): raw NV12, 960x1080, two 960x540 pictures
  stacked (top: the camera alone; bottom: with the look). That socket exists only while the
  stream runs and goes away when it restarts (an fps change), so it is waited for like a missing
  FIFO (with `kRetryAfterError` polling where its folder can't be watched), and a read error
  retries after `kRetryAfterError`.
- A stacked source reports one picture as `frameSize`. `PictureMaterial`'s `split` uniform picks
  the half per fragment: left of it the top picture, right of it the bottom one, the sampled y
  halved and offset. `VideoFeed.split` is a share of the item's width (-1, the default, shows only
  the bottom picture). A negative uniform leaves sampling untouched, which is what the overview's
  pictures and every other feed get.
