"""Independent gate tests with synthetic rows; not physical simulation."""
import csv
import tempfile
import unittest
from pathlib import Path
from check_brain_behavior import contract, read_trace, DRIVES, BOOLS


def row(i, action='Rest', phase='Hold', goal='Hold', **changes):
    r={k:'false' for k in BOOLS}
    r.update({k:'0.5' for k in DRIVES})
    r.update(tick=str(i),action=action,phase=phase,goal=goal,rail='',goal_s='0',pace='',body_x='1000',body_y='700',heading='0',speed='0',clearance='9',prey_x='0',prey_y='0',visit_left='0',visit_right='0',stopped='true')
    r.update({k:str(v) for k,v in changes.items()})
    return r


class Gate(unittest.TestCase):
    def read(self, rows, ticks=None):
        with tempfile.TemporaryDirectory() as root:
            p=Path(root)/'trace.csv'
            with p.open('w',newline='') as f:
                w=csv.DictWriter(f,rows[0].keys());w.writeheader();w.writerows(rows)
            return read_trace(p,len(rows) if ticks is None else ticks)

    def test_rest_must_physically_rest(self):
        good=[row(i,energy=str(0.2+i*0.0001)) for i in range(600)]
        self.assertEqual(contract(self.read(good),'generic','quiet_hold')['rest_hold'],600)
        bad=[row(i,phase='Approach',goal='GoTo',speed='45',stopped='false',energy=str(0.2+i*0.0001)) for i in range(600)]
        with self.assertRaises(ValueError): contract(self.read(bad),'generic','quiet_hold')

    def test_flee_requires_movement(self):
        stationary=[row(i,'Flee','Approach','GoTo',pace='Run',reflex='true') for i in range(900)]
        with self.assertRaises(ValueError): contract(self.read(stationary),'generic','escape_vibration')
        moving=[row(i,'Flee','Approach','GoTo',pace='Run',speed=str(min(i*3,100)),body_x=str(1000+i*0.5),reflex='true',stopped='false') for i in range(900)]
        self.assertEqual(contract(self.read(moving),'generic','escape_vibration')['flee_ticks'],900)

    def test_lingering_cursor_no_explore(self):
        rows=[row(i,'Freeze','Hold',reflex='true',threat_input='true') if i<360 else row(i) for i in range(1800)]
        self.assertEqual(contract(self.read(rows),'shy','lingering_cursor')['first'],'Freeze')
        rows[200]=row(200,'Explore','Approach','GoTo',threat_input='true',stopped='false')
        with self.assertRaises(ValueError):contract(self.read(rows),'shy','lingering_cursor')

    def test_ack_and_incomplete_trace(self):
        rows=[row(0,'Hunt','Strike',prey_input='true',prey_landed='true',capture='true'),row(1,'Hunt','Eat',ack='true',hunger='0.42')]
        self.read(rows)
        rows[1]['ack']='false'
        with self.assertRaises(ValueError): self.read(rows)
        with self.assertRaises(ValueError): self.read(rows,3)

    def test_flapping_and_blocked_rejected(self):
        with self.assertRaises(ValueError): self.read([row(0,'Rest'),row(1,'Explore'),row(2,'Rest')])
        with self.assertRaises(ValueError): self.read([row(0,blocked='true')])

    def test_medium_temperament_is_a_contract(self):
        bold=[row(i,'Observe','Face','Face') for i in range(600)]
        shy=[row(i,'Freeze',reflex='true') for i in range(600)]
        self.assertEqual(contract(self.read(bold),'bold','medium_cursor')['reflex'],'false')
        self.assertEqual(contract(self.read(shy),'shy','medium_cursor')['reflex'],'true')
        with self.assertRaises(ValueError): contract(self.read(shy),'bold','medium_cursor')

    def test_shared_junction_cannot_fake_exploration(self):
        rows=[row(i,'Explore','Approach','GoTo',visit_left=1,visit_right=1,transferred='true' if i==10 else 'false',body_x=1200,body_y=794) for i in range(3600)]
        with self.assertRaises(ValueError): contract(self.read(rows),'generic','explore_T')
        rows[-1]['body_x']='1400';rows[-1]['body_y']='800'
        self.assertEqual(contract(self.read(rows),'generic','explore_T')['transfers'],1)

if __name__=='__main__':unittest.main()
