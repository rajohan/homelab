"""Relay one private Docker exec stream to x11vnc's required duplex inetd socket."""
import os
import socket
import subprocess
import sys
import threading

if len(sys.argv) != 2 or sys.argv[1] not in ("view", "input", "control"):
    raise SystemExit(2)

parent, child = socket.socketpair()
display, authority = ":99", "/tmp/mira-browser.xauth"
arguments = [
    "/usr/bin/x11vnc", "-inetd", "-display", display,
    "-auth", authority, "-quiet", "-nosel", "-noremote", "-xkb",
]
if sys.argv[1] == "view":
    arguments.extend(["-viewonly", "-nocursor"])
elif sys.argv[1] == "input":
    # -nofb disables XFixes cursor shapes. Black out the complete Xvfb screen so
    # this channel sends the real cursor to noVNC without streaming the page twice.
    width, height = map(int, subprocess.check_output(
        ["/usr/bin/xdotool", "getdisplaygeometry"], timeout=3,
        env={**os.environ, "DISPLAY": display, "XAUTHORITY": authority}
    ).split())
    # This private display starts Openbox directly and never runs a login greeter.
    arguments.extend(["-blackout", f"{width}x{height}+0+0", "-cursor", "most",
                      "-env", "X11VNC_AVOID_WINDOWS=never"])
# The two channels must respond to changes even when their own pixels are idle.
arguments.extend(["-sb", "0", "-nonap", "-wait", "10", "-defer", "5"])
process = subprocess.Popen(
    arguments, stdin=child, stdout=child, stderr=subprocess.DEVNULL, close_fds=True
)
child.close()

def receive():
    """Forward client input; EOF revokes the input process immediately."""
    try:
        while data := os.read(0, 65536):
            parent.sendall(data)
    except OSError:
        pass
    finally:
        process.terminate()

threading.Thread(target=receive, daemon=True).start()
try:
    while data := parent.recv(65536):
        remaining = memoryview(data)
        while remaining:
            remaining = remaining[os.write(1, remaining):]
except OSError:
    pass
finally:
    parent.close()
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
