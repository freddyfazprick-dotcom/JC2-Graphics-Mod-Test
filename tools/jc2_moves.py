#!/usr/bin/env python3
"""
jc2_moves - puts JC2Mod's own movements into copies of the game's state machines.

  python3 jc2_moves.py <folder with BaseStateMachine.afsm and npc_combat_base.afsm> <folder with the files of animations.blz>
                       <folder with the clips of jc2_makeclips.py> <output folder>

Writes basestatemachine.afsm, npc_combat_base.afsm, kc001_base.asb and animations.blz, which go into the game's
dropzone folder. They contain the game's own data and are never published.

A state machine has states and transitions. A transition names the action that triggers it, its conditions and where it
leads; a state lists the transitions that work in it, the first one that fits wins. The .asb file says which clips a
state plays. Every new state is a copy of the game's nearest one with other clips, numbers and transitions.
"""
import copy, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import jc2arc, jc2prop
from lookup3 import hashlittle

H = lambda s: hashlittle(s.encode())
ROOT, TRANS, STATES, CONDS = 0xbad34c50, 0x49e4a9fe, 0x60950642, 0x4a7ffa82
NAME, CLASS, ACTION, TARGET, WANTED = 0x3a4ca003, 0x501691b0, 0x186fe1a8, 0x45f9d071, 0x664c2c54
SPEED, BASE_SPEED, WALK_AT, RUN_AT = 0xdd70f454, 0x943b6891, 0xe6963dbd, 0x7ef333c9
SETS, ANIMS, OF_STATE = 0x795a87b3, 0x28fa9c38, 0xbe52aa3d
A_NAME, A_FILES, A_STATE, A_IN, A_OUT, A_END, A_LOOP = 0x0703fc2d, 0xc516d565, 0xbd485dde, 0x371aba7e, 0x57ab7197, 0x96270a00, 0xc29bffc6
SLOT = dict(first=0x3538c755, second=0x25759a4f, third=0x077436bf, left=0x3df4b2b3, right=0x857f306c, up=0x499e99cf, down=0xcb62b300, dash=0xffc17b5f, ninth=0xe48c9517, tenth=0xad5f65a3)
CLIPS = 'Animations\\Character\\Shared\\OnFoot\\'

# ---- a node is a list of sections: type 4 holds child nodes, type 5 values, both sorted by key
def section(n, kind):
    for s in n:
        if s[0] == kind: return s[1]
    s = [kind, []]; n.append(s); n.sort(key=lambda s: s[0]); return s[1]
def child(n, key): return next((e[1] for e in section(n, 4) if e[0] == key), None)
def value(n, key): e = next((e for e in section(n, 5) if e[0] == key), None); return None if e is None else e[2].decode() if e[1] == 3 else e[2]
def put(n, key, new):
    l = section(n, 4); l[:] = sorted([e for e in l if e[0] != key] + [[key, new]], key=lambda e: e[0])
def setv(n, key, v):
    t = 4 if isinstance(v, tuple) else 3 if isinstance(v, str) else 2 if isinstance(v, float) else 1; v = v.encode() if t == 3 else v
    l = section(n, 5); l[:] = sorted([e for e in l if e[0] != key] + [[key, t, v]], key=lambda e: e[0])
def named(n, name, key=NAME): return next(e[1] for e in section(n, 4) if value(e[1], key) == name)

class Machine:
    def __init__(self, path): self.nodes = jc2prop.read_tree(open(path, 'rb').read()); self.root = child(self.nodes[0], ROOT); self.trans, self.states = child(self.root, TRANS), child(self.root, STATES)
    def transition(self, name, action, target, *conds):
        """conds: names of the game's conditions; a leading '!' asks for the opposite."""
        n = []; c = []
        for i, x in enumerate(conds): setv(c, H('Condition%d' % i), x.lstrip('!'))
        if conds: put(n, CONDS, c)
        if any(x[0] == '!' for x in conds):
            w = []
            for i, x in enumerate(conds): setv(w, H('Condition%d' % i), int(x[0] != '!'))
            put(n, WANTED, w)
        setv(n, NAME, name); setv(n, ACTION, action); setv(n, TARGET, target); assert child(self.trans, H(name)) is None, name; put(self.trans, H(name), n); return name
    def list(self, state):
        """In the order of their numbers, 0 to 63; numbers may be missing and the game stops at 64 (0x494c40)."""
        t = child(named(self.states, state), TRANS); return [v for v in (value(t, H('Transition%d' % i)) for i in range(64)) if v] if t else []
    def set_list(self, state, names): self._list(named(self.states, state), names)
    def _list(self, s, names):
        assert len(names) <= 64; t = []
        for i, x in enumerate(names): setv(t, H('Transition%d' % i), x)
        put(s, TRANS, t)
    def state(self, name, like, names, **numbers):
        s = copy.deepcopy(named(self.states, like)); setv(s, NAME, name); self._list(s, names)
        for k, v in numbers.items(): setv(s, globals()[k], float(v))
        assert child(self.states, H(name)) is None, name; put(self.states, H(name), s)
    def save(self, path): open(path, 'wb').write(jc2prop.write_tree(self.nodes))

class Anims:
    def __init__(self, path): self.nodes = jc2prop.read_tree(open(path, 'rb').read()); r = child(self.nodes[0], SETS); self.anims, self.of = child(r, ANIMS), child(r, OF_STATE); self.clips = []
    def add(self, state, like, clips, blend=None, out=None, end=None, sound=True):
        """clips: one name, or {slot: name}. Names without folder and ending."""
        a = copy.deepcopy(named(self.anims, value(named(self.of, like, A_STATE), A_NAME), A_NAME)); name = 'ANIM_' + state[2:]; setv(a, A_NAME, name)
        clips = clips if isinstance(clips, dict) else {'first': clips}; f = []
        for k, c in clips.items(): setv(f, SLOT[k], CLIPS + c + '.ban'); self.clips.append(c)
        put(a, A_FILES, f)
        for k, v in ((A_IN, blend), (A_OUT, out), (A_END, end)):
            if v is not None: setv(a, k, float(v))
        if not sound:
            a[:] = [s if s[0] != 4 else [4, [e for e in s[1] if e[0] != 0x853cd6d9]] for s in a]; setv(a, 0x4d026d5b, '')
        put(self.anims, H(name), a); m = []; setv(m, A_NAME, name); setv(m, A_STATE, state); put(self.of, H(state), m)
    def save(self, path): open(path, 'wb').write(jc2prop.write_tree(self.nodes))

WALK8 = dict(first='idle', second='wk_fwd', third='run_fwd', left='run_lean_lft', right='run_lean_rgt', up='run_fwd_up', down='run_fwd_down', dash='dash_fwd')
AIM10 = dict(first='run_fwd', second='wk_fwd', third='run_rgt', left='wk_rgt', right='runstrafe_rgt', up='run_lft', down='wkstrafe_rgt', dash='wk_lft', ninth='runstrafe_lft', tenth='wkstrafe_lft')
def swap(names, change):
    """The list with some names replaced; None drops one."""
    out = [change.get(n, n) for n in names]; return [n for n in out if n]

def player(m):
    t = m.transition; nav, aim, rest = m.list('S_UPRIGHT_BASIC_NAVIGATION'), m.list('S_UPRIGHT_STRAFE'), m.list('S_CROUCH')
    MOVE, STILL = 'C_MIN_INPUT_CONDITION_CROUCH', 'C_MAX_INPUT_CONDITION'
    # crouched walking
    to_walk = t('T_JM_CROUCH_TO_WALK', 'ACT_UPDATE', 'S_CROUCH_WALK', MOVE); go = t('T_JM_CROUCH_WALK', 'ACT_NAVIGATE', 'S_CROUCH_WALK'); down = t('T_JM_DOWN_TO_WALK', 'ACT_CROUCH', 'S_CROUCH_WALK', MOVE)
    stop = [t('T_JM_WALK_REST', 'ACT_UPDATE', 'S_CROUCH', STILL), t('T_JM_WALK_NONE', 'ACT_NONE', 'S_CROUCH'), t('T_JM_WALK_STOP', 'ACT_UPRIGHT_STOP', 'S_CROUCH')]
    strafe = t('T_JM_CROUCH_STRAFE', 'ACT_STRAFE', 'S_CROUCH_STRAFE'); up = t('T_JM_STAND', 'ACT_JM_STAND', 'S_UPRIGHT_BASIC_NAVIGATION'); aim_up = t('T_JM_STAND_STRAFE', 'ACT_JM_STAND', 'S_UPRIGHT_STRAFE')
    aim_go = t('T_JM_STRAFE_TO_WALK', 'ACT_NAVIGATE', 'S_CROUCH_WALK', 'C_WAIT_FOR_MAINBODY_BLEND_TO_FINISH')
    m.state('S_CROUCH_WALK', 'S_UPRIGHT_BASIC_NAVIGATION', [up] + stop + swap(nav, {'T_BASIC_NAVIGATION': go, 'T_STRAFE': strafe, 'T_UPRIGHT_STOP': None, 'T_DOWN_TO_CROUCH': None, 'T_IDLE_VARIED': None, 'T_UPRIGHT_TURN_180': None}),
            SPEED=1.5, BASE_SPEED=.6, WALK_AT=.9, RUN_AT=1.48)
    m.state('S_CROUCH_STRAFE', 'S_UPRIGHT_STRAFE', [aim_up] + swap(aim, {'T_STRAFE': strafe, 'T_IDLE': 'T_JM_WALK_NONE', 'T_BASIC_NAVIGATION_WAIT_FOR_BLEND': aim_go, 'T_RUN_STRAFE_RIGHT_TURN': None, 'T_RUN_STRAFE_LEFT_TURN': None, 'T_STRAFE_STOP_CW': None, 'T_STRAFE_STOP_CCW': None}),
            SPEED=1.5, BASE_SPEED=.6)
    m.set_list('S_CROUCH', swap(rest, {'T_CROUCH_TO_BASIC_BASIC_NAVIGATION': to_walk})); m.set_list('S_DOWN_TO_CROUCH', swap(m.list('S_DOWN_TO_CROUCH'), {'T_CROUCH_TO_BASIC_BASIC_NAVIGATION': to_walk}))
    m.set_list('S_UPRIGHT_BASIC_NAVIGATION', [down] + nav); m.set_list('S_UPRIGHT_IDLE', [down] + m.list('S_UPRIGHT_IDLE'))
    # lying down; JC2Mod starts and ends it
    rise = [t('T_JM_PRONE_RISE', 'ACT_JM_RISE', 'S_JM_PRONE_UP'), t('T_JM_PRONE_JUMP', 'ACT_JUMP_UP', 'S_JM_PRONE_UP'), t('T_JM_PRONE_JUMP_AT', 'ACT_JUMP_AT', 'S_JM_PRONE_UP')]
    always = ['T_FALL', 'T_SWIM_ENTER_WATER_UPDATE', 'T_EVADE']
    m.state('S_JM_PRONE_DOWN', 'S_DOWN_TO_CROUCH', always + [t('T_JM_PRONE_LAID', 'ACT_UPDATE', 'S_JM_PRONE', 'C_WAIT_FOR_ANIM_TO_FINISH')])
    m.state('S_JM_PRONE', 'S_CROUCH', always + rise + ['T_REEL', t('T_JM_PRONE_TO_CRAWL', 'ACT_UPDATE', 'S_JM_CRAWL', MOVE)])
    m.state('S_JM_CRAWL', 'S_UPRIGHT_BASIC_NAVIGATION', always + rise + ['T_REEL', t('T_JM_CRAWL_REST', 'ACT_UPDATE', 'S_JM_PRONE', STILL), t('T_JM_CRAWL_NONE', 'ACT_NONE', 'S_JM_PRONE'), t('T_JM_CRAWL_STOP', 'ACT_UPRIGHT_STOP', 'S_JM_PRONE'), t('T_JM_CRAWL_ON', 'ACT_NAVIGATE', 'S_JM_CRAWL')],
            SPEED=1.1, BASE_SPEED=.5, WALK_AT=.75, RUN_AT=1.08)
    m.state('S_JM_PRONE_UP', 'S_DOWN_TO_CROUCH', always + ['T_CROUCH_UPDATE_WAIT'])
    laid = always + ['T_JM_PRONE_LAID']
    for s in ('DIVE', 'ROLL_LEFT', 'ROLL_RIGHT'): m.state('S_JM_' + s, 'S_DOWN_TO_CROUCH', laid)
    # close combat; JC2Mod says when
    let_go = t('T_JM_RELEASE', 'ACT_JM_RELEASE', 'S_UPRIGHT_IDLE'); kick = m.list('S_CLOSE_COMBAT_KICK')
    for s in ('JAB', 'CROSS', 'ELBOW', 'GRAB', 'CHOKE', 'THROW', 'SLAM'): m.state('S_JM_' + s, 'S_CLOSE_COMBAT_KICK', kick)
    # walls and edges: JC2Mod moves him and picks every next state, so only its own signal leads out
    for s in ('VAULT', 'MOUNT', 'CLIMB', 'REACH', 'PULL'): m.state('S_JM_' + s, 'S_DOWN_TO_CROUCH', [let_go])
    for s in ('HANG', 'HANG_LEFT', 'HANG_RIGHT'): m.state('S_JM_' + s, 'S_CROUCH', [let_go])
    m.state('S_JM_HOLD', 'S_CROUCH', [let_go, 'T_FALL', 'T_SWIM_ENTER_WATER_UPDATE', t('T_JM_HOLD_TO_WALK', 'ACT_UPDATE', 'S_JM_HOLD_WALK', MOVE)])
    m.state('S_JM_HOLD_WALK', 'S_UPRIGHT_BASIC_NAVIGATION', [let_go, 'T_FALL', 'T_SWIM_ENTER_WATER_UPDATE', t('T_JM_HOLD_REST', 'ACT_UPDATE', 'S_JM_HOLD', STILL), t('T_JM_HOLD_NONE', 'ACT_NONE', 'S_JM_HOLD'), t('T_JM_HOLD_STOP', 'ACT_UPRIGHT_STOP', 'S_JM_HOLD'), t('T_JM_HOLD_ON', 'ACT_NAVIGATE', 'S_JM_HOLD_WALK')],
            SPEED=1.15, BASE_SPEED=.5, WALK_AT=.8, RUN_AT=1.13)
    m.state('S_JM_CARRY', 'S_CROUCH', [let_go, 'T_FALL', 'T_SWIM_ENTER_WATER_UPDATE', t('T_JM_CARRY_TO_WALK', 'ACT_UPDATE', 'S_JM_CARRY_WALK', MOVE)])
    m.state('S_JM_CARRY_WALK', 'S_UPRIGHT_BASIC_NAVIGATION', [let_go, 'T_FALL', 'T_SWIM_ENTER_WATER_UPDATE', t('T_JM_CARRY_REST', 'ACT_UPDATE', 'S_JM_CARRY', STILL), t('T_JM_CARRY_NONE', 'ACT_NONE', 'S_JM_CARRY'), t('T_JM_CARRY_STOP', 'ACT_UPRIGHT_STOP', 'S_JM_CARRY'), t('T_JM_CARRY_ON', 'ACT_NAVIGATE', 'S_JM_CARRY_WALK')],
            SPEED=1.6, BASE_SPEED=.6, WALK_AT=.96, RUN_AT=1.55)
    # turning on the spot is one more way of walking there: without it he would stand still for a moment
    for s in ('S_CROUCH_WALK', 'S_JM_CRAWL', 'S_JM_HOLD_WALK', 'S_JM_CARRY_WALK'): m.set_list(s, m.list(s) + [t('T_JM_TURN_' + s[2:], 'ACT_UPRIGHT_TURN_180', s)])
def npc(m):
    let_go = m.transition('T_JM_RELEASE', 'ACT_JM_RELEASE', 'S_UPRIGHT_IDLE')
    for s in ('HELD', 'HELD_WALK', 'TALK', 'HANDS_UP', 'CARRIED'): m.state('S_JM_' + s, 'S_HITREACT_STUMBLE_BACKWARD', [let_go])
    for s in ('CHOKED', 'THROWN'): m.state('S_JM_' + s, 'S_HITREACT_STUMBLE_BACKWARD', [let_go, 'T_IDLE_UPDATE'])
    # a move the game has and never plays: getting up out of cover, in place of jumping straight to standing
    l = m.list('S_COVER_HIDDEN'); m.set_list('S_COVER_HIDDEN', swap(l, {'T_COVER_TO_IDLE': 'T_LEAVE_COVER'}))
def clips(a):
    eight = lambda p, idle: {k: idle if v == 'idle' else p + v for k, v in WALK8.items()}
    a.add('S_CROUCH_WALK', 'S_UPRIGHT_BASIC_NAVIGATION', eight('jm_cr_', 'cr_idle'), blend=.25, out=.25); a.add('S_CROUCH_STRAFE', 'S_UPRIGHT_STRAFE', {k: 'jm_cr_' + v for k, v in AIM10.items()}, blend=.2)
    a.add('S_JM_PRONE_DOWN', 'S_DOWN_TO_CROUCH', 'jm_prone_down', blend=.18, end=.12); a.add('S_JM_PRONE', 'S_CROUCH', 'jm_prone_idle', blend=.25)
    a.add('S_JM_CRAWL', 'S_UPRIGHT_BASIC_NAVIGATION', eight('jm_prone_', 'jm_prone_idle'), blend=.25, out=.25, sound=False); a.add('S_JM_PRONE_UP', 'S_DOWN_TO_CROUCH', 'jm_prone_up', blend=.15, end=.1)
    a.add('S_JM_DIVE', 'S_DOWN_TO_CROUCH', 'jm_dive', blend=.08, end=.08)
    for s in ('left', 'right'): a.add('S_JM_ROLL_' + s.upper(), 'S_DOWN_TO_CROUCH', 'jm_roll_' + s, blend=.08, end=.08)
    for s, b in (('vault', .08), ('mount', .08), ('climb', .10), ('reach', .10), ('pull', .10)): a.add('S_JM_' + s.upper(), 'S_DOWN_TO_CROUCH', 'jm_' + s, blend=b, end=0)
    for s in ('hang', 'hang_left', 'hang_right'): a.add('S_JM_' + s.upper(), 'S_CROUCH', 'jm_' + s, blend=.15)
    a.add('S_JM_CARRY', 'S_CROUCH', 'jm_carry_idle', blend=.25); a.add('S_JM_CARRY_WALK', 'S_UPRIGHT_BASIC_NAVIGATION', eight('jm_carry_', 'jm_carry_idle'), blend=.25, out=.25)
    for s, end in (('jab', .12), ('cross', .14), ('elbow', .15), ('grab', .05), ('choke', .3), ('throw', .2), ('slam', .2)): a.add('S_JM_' + s.upper(), 'S_CLOSE_COMBAT_KICK', 'jm_cqc_' + s, blend=.08 if s in ('jab', 'cross') else .12, end=end, sound=s in ('jab', 'cross', 'elbow'))
    a.add('S_JM_HOLD', 'S_CROUCH', 'jm_cqc_hold_idle', blend=.15); a.add('S_JM_HOLD_WALK', 'S_UPRIGHT_BASIC_NAVIGATION', eight('jm_cqc_hold_', 'jm_cqc_hold_idle'), blend=.2, out=.2)
    for s, c in (('HELD', 'jm_cqc_held'), ('HELD_WALK', 'jm_cqc_held_walk'), ('TALK', 'jm_cqc_talk'), ('HANDS_UP', 'jm_hands_up'), ('CARRIED', 'jm_carried')): a.add('S_JM_' + s, 'S_CROUCH', c, blend=.2)
    for s in ('choked', 'thrown'): a.add('S_JM_' + s.upper(), 'S_DOWN_TO_CROUCH', 'jm_cqc_' + s, blend=.1, end=0)

def check(path, anims, have):
    """What the game will look for: every transition, condition, state and clip has to exist, keys are sorted and lists have no gaps."""
    m = Machine(path); bad = []
    def order(n):
        for kind, body in n:
            k = [e[0] for e in body]
            if k != sorted(set(k)): bad.append('order')
            if kind == 4:
                for e in body: order(e[1])
    for n in m.nodes: order(n)
    states = {value(e[1], NAME): e for e in section(m.states, 4)}; trans = {value(e[1], NAME): e for e in section(m.trans, 4)}; conds = {value(e[1], NAME) for e in section(child(m.root, CONDS), 4)}
    played = {value(e[1], A_STATE): value(e[1], A_NAME) for e in section(anims.of, 4)}; known = {value(e[1], A_NAME): e[1] for e in section(anims.anims, 4)}
    for n, (k, s) in states.items():
        for x in m.list(n):
            if x not in trans: bad.append(f'{n}: transition {x}')
        if '_JM_' in n or n in ('S_CROUCH_WALK', 'S_CROUCH_STRAFE'):
            if k != H(n): bad.append(n + ': key')
            a = known.get(played.get(n)); files = [e[2].decode() for e in section(child(a, A_FILES), 5)] if a else []
            if len(files) != {'CBasicNavigationState': 8, 'CAimNavigationState': 10}.get(value(s, CLASS), 1): bad.append(f'{n}: {len(files)} clips')
            for f in files:
                if f.split('\\')[-1].lower() not in have: bad.append(f'{n}: clip {f}')
    for n, (k, t) in trans.items():
        if k != H(n) or value(t, TARGET) not in states: bad.append(f'{n}: target {value(t, TARGET)}')
        c = child(t, CONDS)
        for e in section(c, 5) if c else ():
            if e[2].decode() not in conds: bad.append(f'{n}: condition {e[2]}')
    return bad, len(states), len(trans)

def main(machines, archive, own, out):
    os.makedirs(out, exist_ok=True); find = lambda d, n: os.path.join(d, next(f for f in os.listdir(d) if f.lower() == n))
    vanilla = Anims(find(archive, 'kc001_base.asb')); before = [check(find(machines, f), vanilla, set())[0] for f in ('basestatemachine.afsm', 'npc_combat_base.afsm')]
    a = Anims(find(archive, 'kc001_base.asb')); clips(a); a.save(os.path.join(out, 'kc001_base.asb'))
    for f, make in (('basestatemachine.afsm', player), ('npc_combat_base.afsm', npc)): m = Machine(find(machines, f)); make(m); m.save(os.path.join(out, f))
    # the archive: the game's files in their old order, the new list of clips in place, the new clips behind them
    raw = open(os.path.join(archive, '..', 'animations.blz'), 'rb').read(); files, packed, ver = jc2arc.sarc_files(raw); names = {n.replace('/', '\\').split('\\')[-1].lower() for n, _ in files}
    asb = open(os.path.join(out, 'kc001_base.asb'), 'rb').read(); files = [(n, asb if n.lower().endswith('kc001_base.asb') else d) for n, d in files]; prefix = next(n for n, _ in files if n.lower().endswith('cr_idle.ban'))[:-len('cr_idle.ban')]
    for c in sorted(set(a.clips)):
        if c.startswith('jm_'): files.append((prefix + c + '.ban', open(os.path.join(own, c + '.ban'), 'rb').read())); names.add(c + '.ban')
    blz = jc2arc.sarc_write(files, compressed=packed, ver=ver); open(os.path.join(out, 'animations.blz'), 'wb').write(blz)
    assert jc2arc.sarc_files(blz)[0] == files
    ok = True; new = Anims(os.path.join(out, 'kc001_base.asb'))
    for f, old in zip(('basestatemachine.afsm', 'npc_combat_base.afsm'), before):
        bad, s, t = check(os.path.join(out, f), new, names); bad = [b for b in bad if b not in old]; print(f'{f}: {s} states, {t} transitions, {"fine" if not bad else bad}'); ok &= not bad
    print(f'animations.blz: {len(files)} files, {len(blz)} bytes'); return ok
if __name__ == '__main__': sys.exit(0 if main(*sys.argv[1:5]) else 1)
