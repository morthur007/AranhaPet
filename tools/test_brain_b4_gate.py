import unittest
import check_brain_soak as soak
import check_motor_model as model


def rows(n):
    for i in range(n):
        r={k:'0' for k in soak.DRIVES}
        r.update(tick=str(i),action='Rest',phase='Hold',goal='Hold',rail='',s='0',pace='',body_x='1000',body_y='700',heading='0',speed='0',stopped='true',reflex='false',blocked='false',transferred='false',clamps='0',hunger=f'{0.45+(i+1)*0.0002/60:.12f}',energy='0.8',silk='1',clearance='10',ants='0',flies='0',airborne='0',request='',confirmed='',ack='',rejected='',nutrition='0',paired_equal='true',proof_kind='',proof_distance_px='',proof_radius_px='',proof_size_px='',proof_max_size_px='',proof_landed='',prey_state='',scores=';'.join(a+':0.1' for a in soak.ACTIONS))
        r.update({k:'0' for k in soak.EVENTS});yield r


def timing_rows():
    for kind in model.PRIMITIVES:
        train=model.grid(kind)
        for pace in model.PACES:
            for partition,xs in [('train',train),('holdout',[(a+b)/2 for a,b in zip(train,train[1:])])]:
                for x in xs:
                    a=100+int(x*2);s=a+50
                    r=dict(partition=partition,primitive=kind,pace=pace,extent=str(x),arrival_ticks=str(a),settled_ticks=str(s),clearance='9',predicted_arrival='',predicted_settled='',error_arrival='',error_settled='',status='PASS',error='')
                    if partition=='holdout':r.update(predicted_arrival=str(a),predicted_settled=str(s),error_arrival='0',error_settled='0')
                    yield r


class Gates(unittest.TestCase):
    def test_short_complete_trace(self):
        self.assertFalse(soak.check(rows(60),60)['errors'])
    def test_hunger_without_ack_rejected(self):
        data=list(rows(60));data[20]['hunger']='0.1'
        with self.assertRaisesRegex(ValueError,'hunger accounting'):soak.check(data,60)
    def test_missing_tick(self):
        with self.assertRaisesRegex(ValueError,'incomplete'):soak.check(rows(59),60)
    def test_blocked_replay_rejected(self):
        data=list(rows(60));data[4]['blocked']='true'
        with self.assertRaisesRegex(ValueError,'physical/replay'):soak.check(data,60)
    def test_flapping(self):
        data=list(rows(60));data[10]['action']='Explore';data[11]['action']='Rest'
        self.assertIn('A-B-A',soak.check(data,60)['errors'])
    def test_watchdog(self):
        data=list(rows(7200));
        for r in data:r.update(action='Explore',goal='GoTo',rail='window:main',pace='Walk')
        self.assertIn('watchdog',soak.check(data,7200)['errors'])
    def test_no_food_dominance_are_full_contracts(self):
        result=soak.check(rows(60),60,full=True)
        self.assertIn('no spontaneous capture',result['errors']);self.assertIn('single action',result['errors'])
    def test_timing_complete(self):
        self.assertEqual(model.verify(timing_rows()),[])
    def test_timing_missing(self):
        with self.assertRaisesRegex(ValueError,'incomplete'):model.verify(list(timing_rows())[:-1])
    def test_timing_falsified_prediction(self):
        data=list(timing_rows());r=next(r for r in data if r['partition']=='holdout');r['predicted_settled']='9999'
        with self.assertRaisesRegex(ValueError,'inconsistent model prediction'):model.verify(data)
