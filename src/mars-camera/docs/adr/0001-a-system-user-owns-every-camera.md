# A system user owns every camera

Status: accepted (2026-12-08)

The privacy promises (the camera key, the indicator) only hold if no app can open a camera
some other way. A gate running as the logged-in user can't promise that: every other program
of that user has the same device access, and can delete a flag file in the runtime folder. So
a system user, `mars-camera`, owns every real camera device; the logged-in user gets only the
devices the service writes to. Root, or adding the user to the camera group, still gets past
it; that is the accepted limit. Lost: keeping the user-level gate and only hiding devices
from PipeWire, which any app opening /dev/video* directly ignores.
