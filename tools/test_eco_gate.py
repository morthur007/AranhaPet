import unittest
from check_eco_pilot import verify

def row(i,**kwargs):
    data=dict(tick=str(i),action='Rest',phase='Hold',body_x='1000',body_y='700',heading='0',speed='0',hunger='1',energy='0.5',fear='0',clearance='9',ants='0',flies='0',airborne='0',spawn_ant='0',spawn_fly='0',landings='0',takeoffs='0',lost_support='0',request='',confirmed='',ack='',rejected='',nutrition='0',paired_equal='true',proof_kind='',proof_distance_px='',proof_radius_px='',proof_size_px='',proof_max_size_px='',proof_landed='',prey_state='')
    data.update({k:str(v) for k,v in kwargs.items()});return data

class EcoGate(unittest.TestCase):
    def good(self):
        return [row(0,action='Hunt',phase='Strike',speed=80,request=4294967296,confirmed=4294967296,nutrition=0.15,proof_kind="Ant",proof_distance_px=2,proof_radius_px=6,proof_size_px=6,proof_max_size_px=40,proof_landed="true"),row(1,action='Hunt',phase='Eat',hunger=0.85+0.0002/60,ack=4294967296,ants=0)]
    def test_capture_and_accounting(self):
        self.assertEqual(verify(self.good(),'ant_pursuit',2)['captures'],1)
    def test_no_fake_ack(self):
        rows=self.good();rows[1]['ack']='';self.assertRaises(ValueError,verify,rows,'ant_pursuit',2)
        rows=self.good();rows[1]['hunger']='0.5';self.assertRaises(ValueError,verify,rows,'ant_pursuit',2)
    def test_autonomy_requires_birth_and_landing(self):
        rows=[row(0,spawn_ant=1,spawn_fly=1,ants=1,flies=1,airborne=1,prey_state="4294967296:Ant:true:100:100:0:0:6;4294967297:Fly:false:200:200:0:0:8"),row(1,ants=1,flies=1,landings=1,prey_state="4294967296:Ant:true:100:100:0:0:6;4294967297:Fly:true:200:200:0:0:8")]
        self.assertEqual(verify(rows,'autonomous',2)['landings'],1)
        rows[1]['landings']='0';self.assertRaises(ValueError,verify,rows,'autonomous',2)
    def test_replay_and_envelope(self):
        rows=self.good();rows[0]['paired_equal']='false';self.assertRaises(ValueError,verify,rows,'ant_pursuit',2)
        rows=self.good();rows[0]['clearance']='7.99';self.assertRaises(ValueError,verify,rows,'ant_pursuit',2)
    def test_capture_requires_spatial_evidence(self):
        rows=self.good();rows[0]["proof_distance_px"]="7";self.assertRaises(ValueError,verify,rows,"ant_pursuit",2)
    def test_incomplete_trace(self):self.assertRaises(ValueError,verify,self.good(),'ant_pursuit',3)
if __name__=='__main__':unittest.main()
