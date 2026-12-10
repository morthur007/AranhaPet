import unittest
from check_brain_resume import check, DRIVES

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

if __name__=='__main__':unittest.main()
