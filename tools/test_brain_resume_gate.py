import unittest
from check_brain_resume import check, DRIVES, scheduled_quiet_interrupt

class GateTests(unittest.TestCase):
    def row(self):
        return dict(tick='0',action='Rest',phase='Hold',goal='Hold',reflex='false',mode='ground',x='1100',y='700',speed='0',stopped='true',blocked='false',clearance='10',**{k:'0.5' for k in DRIVES},visible_prey='0',eligible_prey='0',routed_prey='0',target='',nearest_mouth='',hunt_score='0',jump_gate='NotGoal',launch='',launch_target='',landed='false',preload_energy='0',jump_debit='0',spent='0',request='',confirmed='',ack='',nutrition='0',proof_distance='',proof_radius='',proof_size='',proof_max='',proof_landed='',spawn_ant='0',spawn_fly='0',fly_landings='0',takeoffs='0',ants='0',flies='0',airborne='0',paired='true',elapsed_ms='1') | {'hunger':str(.45+.0002/60),'energy':str(.85-.0001/60)}
    def test_valid_diagnostic(self): self.assertEqual(check([self.row()],1)['errors'],[])
    def test_full_not_approved_without_food(self): self.assertIn('no spontaneous capture',check([self.row()],1,True)['errors'])
    def test_unearned_energy(self):
        r=self.row();r['spent']='0.01'
        with self.assertRaisesRegex(ValueError,'energy ledger'):check([r],1)
    def test_bad_ground_margin(self):
        r=self.row();r['clearance']='7'
        with self.assertRaisesRegex(ValueError,'ground contract'):check([r],1)
    def test_orphan_jump(self):
        r=self.row();r.update(mode='jump',clearance='',jump_gate='Active')
        with self.assertRaisesRegex(ValueError,'orphan jump'):check([r],1)
    def test_bad_opportunity(self):
        r=self.row();r['eligible_prey']='1'
        with self.assertRaisesRegex(ValueError,'opportunity'):check([r],1)
    def test_unearned_drive_energy(self):
        r=self.row();r['energy']='0.9'
        with self.assertRaisesRegex(ValueError,'drive energy accounting'):check([r],1)
    def test_unearned_food(self):
        r=self.row();r['hunger']='0.3'
        with self.assertRaisesRegex(ValueError,'food ledger'):check([r],1)

    def test_quiet_boundary_is_external_interrupt(self):
        r=self.row(); r.update(jump_gate='QuietOrWorld')
        self.assertTrue(scheduled_quiet_interrupt(6000,r))
        self.assertTrue(scheduled_quiet_interrupt(56400,r))
        self.assertFalse(scheduled_quiet_interrupt(5999,r))
        self.assertFalse(scheduled_quiet_interrupt(6001,r))
        for field,value in [('action','Explore'),('phase','Approach'),('goal','GoTo'),('jump_gate','NotGoal'),('mode','jump'),('reflex','true')]:
            self.assertFalse(scheduled_quiet_interrupt(6000,r | {field:value}))

    def test_real_aba_still_fails_but_quiet_interrupt_passes(self):
        # Build complete, stationary, physically valid traces. The external
        # interruption is distinguishable from an identical action sequence
        # driven solely by the policy.
        def trace(edge, gate):
            energy=.85; hunger=.45
            previous=None
            for tick in range(edge+1):
                resting=previous is not None and previous['action']=='Rest'
                energy=min(1.0,max(0.0,energy+(.007 if resting else -.0001)/60))
                hunger=min(1.0,hunger+.0002/60)
                r=self.row() | {'tick':str(tick),'energy':str(energy),'hunger':str(hunger)}
                if tick==edge-1: r['action']='Explore'
                if tick==edge: r['jump_gate']=gate
                previous=r
                yield r
        result=check(trace(6000,'QuietOrWorld'),6001)
        self.assertEqual(result['errors'],[])
        self.assertEqual(result['scheduled_quiet_interruptions'],[6000])
        for edge,gate in [(6000,'NotGoal'),(6001,'QuietOrWorld'),(119,'QuietOrWorld')]:
            result=check(trace(edge,gate),edge+1)
            self.assertIn(f'A-B-A {edge}',result['errors'])
            self.assertEqual(result['scheduled_quiet_interruptions'],[])

    def test_deliberate_preparation_requires_hold_and_target(self):
        r=self.row() | dict(action='Hunt', phase='Strike', goal='Hold', target='4294967296', jump_gate='PreparingHunt')
        self.assertEqual(check([r],1)['errors'],[])
        for field,value in [('action','Explore'),('phase','Stalk'),('goal','GoTo'),('target','')]:
            with self.assertRaisesRegex(ValueError,'invalid deliberate preparation'):
                check([r | {field:value}],1)

    def test_deliberate_preparation_is_bounded_and_identity_is_stable(self):
        def trace(n, change=False):
            energy=.85; hunger=.45
            for i in range(n):
                energy-=.0001/60; hunger+=.0002/60
                yield self.row() | dict(tick=str(i), action='Hunt', phase='Strike', goal='Hold', target='4294967297' if change and i else '4294967296', jump_gate='PreparingHunt', energy=str(energy), hunger=str(hunger))
        self.assertEqual(check(trace(120),120)['errors'],[])
        with self.assertRaisesRegex(ValueError,'preparation deadline'):
            check(trace(121),121)
        with self.assertRaisesRegex(ValueError,'target identity'):
            check(trace(2,True),2)

if __name__=='__main__':unittest.main()
