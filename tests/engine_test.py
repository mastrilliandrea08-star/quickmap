import time, threading, sys, os
from evdev import UInput, InputDevice, ecodes as e, list_devices
cap = {e.EV_KEY: [e.BTN_LEFT, e.BTN_RIGHT, e.BTN_MIDDLE, e.BTN_SIDE, e.BTN_EXTRA],
       e.EV_REL: [e.REL_X, e.REL_Y, e.REL_WHEEL, e.REL_WHEEL_HI_RES]}
ui = UInput(cap, name='QMTest Mouse', vendor=0x1234, product=0x9999)
time.sleep(1.5)  # the service sees it via inotify and grabs it
qm = None
for p in list_devices():
    d = InputDevice(p)
    if d.name == 'QuickMap Test': qm = d
assert qm, 'QuickMap virtual device not found'
got = []
def rd():
    for ev in qm.read_loop():
        if ev.type in (e.EV_KEY, e.EV_REL): got.append((time.time(), ev.type, ev.code, ev.value))
threading.Thread(target=rd, daemon=True).start()
def send(t, c, v):
    ui.write(t, c, v); ui.syn()
def phase(name, fn, wait=0.25):
    got.clear(); t0 = time.time(); fn(); time.sleep(wait)
    print(f'{name}:', [(round((g[0]-t0)*1000,1), e.KEY.get(g[2], g[2]) if g[1]==1 else e.REL.get(g[2]), g[3]) for g in got])
phase('motion', lambda: send(e.EV_REL, e.REL_X, 5))
phase('left (forwarded)', lambda: (send(e.EV_KEY, e.BTN_LEFT, 1), send(e.EV_KEY, e.BTN_LEFT, 0)))
phase('side -> Ctrl+F24', lambda: (send(e.EV_KEY, e.BTN_SIDE, 1), time.sleep(0.05), send(e.EV_KEY, e.BTN_SIDE, 0)))
phase('extra -> macro', lambda: (send(e.EV_KEY, e.BTN_EXTRA, 1), send(e.EV_KEY, e.BTN_EXTRA, 0)), 0.4)
def wheel():
    ui.write(e.EV_REL, e.REL_WHEEL_HI_RES, 120); ui.write(e.EV_REL, e.REL_WHEEL, 1); ui.syn()
def wheeldown():
    ui.write(e.EV_REL, e.REL_WHEEL_HI_RES, -120); ui.write(e.EV_REL, e.REL_WHEEL, -1); ui.syn()
phase('wheel up -> F23', wheel)
phase('wheel down (forwarded)', wheeldown)
phase('right -> disabled', lambda: (send(e.EV_KEY, e.BTN_RIGHT, 1), send(e.EV_KEY, e.BTN_RIGHT, 0)))
phase('middle -> command', lambda: (send(e.EV_KEY, e.BTN_MIDDLE, 1), send(e.EV_KEY, e.BTN_MIDDLE, 0)), 0.5)
print('command executed:', os.path.exists(os.environ["QM_TEST_DIR"] + "/cmd_ok"))
# forwarding latency
lat = []
for i in range(200):
    got.clear(); t0 = time.time(); send(e.EV_REL, e.REL_X, 1)
    while not got and time.time() - t0 < 0.1: time.sleep(0.0001)
    if got: lat.append((got[0][0]-t0)*1000)
lat.sort(); print(f'forwarding latency: median {lat[len(lat)//2]:.3f} ms, p99 {lat[int(len(lat)*0.99)]:.3f} ms, max {lat[-1]:.3f} ms')
# reload: change the side button mapping without releasing and re-grabbing the mouse
import json, socket
def cmd(c):
    s = socket.socket(socket.AF_UNIX); s.connect(os.environ["QM_TEST_DIR"] + "/run/quickmap.sock")
    s.sendall((c + "\n").encode()); s.recv(16); s.close()
cfgp = os.environ["QM_TEST_DIR"] + "/cfg/quickmap/config.json"
cfg = json.load(open(cfgp)); cfg["profiles"][0]["mappings"][0]["action"]["keys"] = [192]
json.dump(cfg, open(cfgp, "w"))
cmd("reload"); time.sleep(0.3)
phase('after reload, side -> F22', lambda: (send(e.EV_KEY, e.BTN_SIDE, 1), send(e.EV_KEY, e.BTN_SIDE, 0)))
phase('release stuck keys', lambda: cmd("unstick"), 0.3)
# stall during reload: motion sent right after "reload"
worst = 0
for i in range(5):
    got.clear(); cmd("reload"); t0 = time.time(); send(e.EV_REL, e.REL_X, 1)
    while not got and time.time() - t0 < 1: time.sleep(0.0001)
    worst = max(worst, (got[0][0] - t0) * 1000 if got else 1000)
    time.sleep(0.1)
print(f'cursor delay during reload: max {worst:.1f} ms')
