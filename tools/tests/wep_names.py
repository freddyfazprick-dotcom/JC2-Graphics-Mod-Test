import sys, itertools
sys.path.insert(0, '/home/user/JC2-Clean-Remaster/Tools')
import jc2prop, lookup3
S = '/tmp/claude-0/s/369473292985/scratchpad'
names = jc2prop.load_names(S + '/exe_names.namelist')
vals = jc2prop.parse(open(S + '/base_dl/props/settings/weapons.bin', 'rb').read(), names)
H = {int(r[0].split('/')[-1][1:], 16) for r in vals if r[0].split('/')[-1].startswith('#')}
W = ('spread accuracy recoil sway aim aiming zoom fov damage rate fire firing cone min max crouch crouched moving move running run '
     'kick camera shake recover recovery time speed angle falloff range ammo clip magazine reload burst shots shot per bullet bullets '
     'projectile velocity force impulse delay cooldown heat overheat spin up down idle walk jump air vehicle player ai npc enemy '
     'precision deviation dispersion inaccuracy scatter pellets num count factor scale multiplier mult distance dist near far start end '
     'horizontal vertical horiz vert x y yaw pitch random rand decay increase decrease growth grow penalty bonus hip ads scope sniper '
     'auto automatic semi single interval sound noise volume radius explosion blast splash armor armour piercing penetration hit health '
     'critical headshot head body limb melee knockback stagger stun push').split()
found = {}
def chk(s):
    v = lookup3.hashlittle(s.encode()) if True else 0
    if v in H and v not in found: found[v] = s
for n in (1, 2, 3):
    for combo in itertools.product(W, repeat=n):
        for sep in ('_', ''):
            if n == 1 and sep == '': continue
            chk(sep.join(combo))
        if n <= 2: chk(''.join(w.capitalize() for w in combo))
print(len(found), 'of', len(H))
for v, s in sorted(found.items(), key=lambda x: x[1]): print('%08x %s' % (v, s))
