import time, threading, sys, os
from evdev import UInput, InputDevice, ecodes as e, list_devices
cap = {e.EV_KEY: [e.BTN_LEFT, e.BTN_RIGHT, e.BTN_MIDDLE, e.BTN_SIDE, e.BTN_EXTRA],
       e.EV_REL: [e.REL_X, e.REL_Y, e.REL_WHEEL, e.REL_WHEEL_HI_RES]}
ui = UInput(cap, name='QMTest Mouse', vendor=0x1234, product=0x9999)
time.sleep(1.5)  # il servizio lo vede via inotify e lo prende
qm = None
for p in list_devices():
    d = InputDevice(p)
    if d.name == 'QuickMap Test': qm = d
assert qm, 'dispositivo virtuale QuickMap non trovato'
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
phase('movimento', lambda: send(e.EV_REL, e.REL_X, 5))
phase('sinistro (inoltrato)', lambda: (send(e.EV_KEY, e.BTN_LEFT, 1), send(e.EV_KEY, e.BTN_LEFT, 0)))
phase('laterale -> Ctrl+F24', lambda: (send(e.EV_KEY, e.BTN_SIDE, 1), time.sleep(0.05), send(e.EV_KEY, e.BTN_SIDE, 0)))
phase('avanti -> macro', lambda: (send(e.EV_KEY, e.BTN_EXTRA, 1), send(e.EV_KEY, e.BTN_EXTRA, 0)), 0.4)
def wheel():
    ui.write(e.EV_REL, e.REL_WHEEL_HI_RES, 120); ui.write(e.EV_REL, e.REL_WHEEL, 1); ui.syn()
def wheeldown():
    ui.write(e.EV_REL, e.REL_WHEEL_HI_RES, -120); ui.write(e.EV_REL, e.REL_WHEEL, -1); ui.syn()
phase('rotella su -> F23', wheel)
phase('rotella giù (inoltrata)', wheeldown)
phase('destro -> disattivato', lambda: (send(e.EV_KEY, e.BTN_RIGHT, 1), send(e.EV_KEY, e.BTN_RIGHT, 0)))
phase('centrale -> comando', lambda: (send(e.EV_KEY, e.BTN_MIDDLE, 1), send(e.EV_KEY, e.BTN_MIDDLE, 0)), 0.5)
print('comando eseguito:', os.path.exists(os.environ["QM_TEST_DIR"] + "/cmd_ok"))
# latenza media inoltro
lat = []
for i in range(200):
    got.clear(); t0 = time.time(); send(e.EV_REL, e.REL_X, 1)
    while not got and time.time() - t0 < 0.1: time.sleep(0.0001)
    if got: lat.append((got[0][0]-t0)*1000)
lat.sort(); print(f'latenza inoltro: mediana {lat[len(lat)//2]:.3f} ms, p99 {lat[int(len(lat)*0.99)]:.3f} ms, max {lat[-1]:.3f} ms')
# ricarica: cambia la mappatura del laterale senza rilasciare e riprendere il mouse
import json, socket
def cmd(c):
    s = socket.socket(socket.AF_UNIX); s.connect(os.environ["QM_TEST_DIR"] + "/run/quickmap.sock")
    s.sendall((c + "\n").encode()); s.recv(16); s.close()
cfgp = os.environ["QM_TEST_DIR"] + "/cfg/quickmap/config.json"
cfg = json.load(open(cfgp)); cfg["profiles"][0]["mappings"][0]["action"]["keys"] = [192]
json.dump(cfg, open(cfgp, "w"))
cmd("reload"); time.sleep(0.3)
phase('dopo reload, laterale -> F22', lambda: (send(e.EV_KEY, e.BTN_SIDE, 1), send(e.EV_KEY, e.BTN_SIDE, 0)))
phase('sblocca tasti', lambda: cmd("unstick"), 0.3)
# blocco durante il ricaricamento: movimento inviato subito dopo "reload"
worst = 0
for i in range(5):
    got.clear(); cmd("reload"); t0 = time.time(); send(e.EV_REL, e.REL_X, 1)
    while not got and time.time() - t0 < 1: time.sleep(0.0001)
    worst = max(worst, (got[0][0] - t0) * 1000 if got else 1000)
    time.sleep(0.1)
print(f'ritardo del cursore durante reload: max {worst:.1f} ms')
