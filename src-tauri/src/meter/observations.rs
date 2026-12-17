use mmk_proto::v1::{self, fact::Body};
use std::collections::BTreeMap;

// A local view over observations. Never emitted on the wire, never combined
// with authoritative hits. IDs and candidate links are scoped to a session.
#[derive(Clone, Default)]
pub(super) struct Observations {
    recent: BTreeMap<u64, v1::Fact>,
    presentation: Option<(u64, u64, Option<String>)>,
}
impl Observations {
    pub fn project(&mut self, f: &v1::Fact) -> Option<v1::Fact> {
        let mut row = f.clone();
        match f.body.as_ref()? {
            Body::DamageFloaterObserved(d) => {
                if d.damage <= 0
                    || d.attacker_instance_id.unwrap_or(0) == 0
                    || d.target_instance_id.unwrap_or(0) == 0
                {
                    return None;
                }
                row.body = Some(Body::Hit(v1::Hit {
                    observed_flags: d.observed_flags,
                    hit_id: d.observation_id,
                    revision: 1,
                    countable: true,
                    target_instance_id: d.target_instance_id,
                    attacker_instance_id: d.attacker_instance_id,
                    damage: Some(d.damage as u64),
                    shield_absorbed: u64::try_from(d.shield_damage).ok(),
                    ..Default::default()
                }));
                self.recent.insert(d.observation_id, row.clone());
                if self.recent.len() > 256 {
                    self.recent.pop_first();
                }
            }
            Body::HitPresentationObserved(p) => {
                self.presentation = p
                    .skill_id
                    .map(|id| (p.observation_id, id, p.skill_name.clone()));
                return None;
            }
            Body::SkillCandidate(c) => {
                let (id, skill, name) = self.presentation.take()?;
                if id != c.presentation_id
                    || c.rule() != v1::SkillCandidateRule::AdjacentPresentationV1
                {
                    return None;
                }
                row = self.recent.remove(&c.floater_id)?;
                let Some(Body::Hit(h)) = &mut row.body else {
                    return None;
                };
                h.revision = 2;
                h.source_kind = v1::HitSourceKind::Skill.into();
                h.source_id = Some(skill);
                h.candidate_name = name;
            }
            Body::Hit(_) => return None,
            _ => {}
        }
        Some(row)
    }
}
#[test]
fn candidate_replaces_original() {
    let fact = |body| v1::Fact {
        body: Some(body),
        ..Default::default()
    };
    let mut o = Observations::default();
    for (attacker_instance_id, target_instance_id) in
        [(None, Some(2)), (Some(1), None), (Some(0), Some(2))]
    {
        assert!(
            o.project(&fact(Body::DamageFloaterObserved(
                v1::DamageFloaterObserved {
                    observation_id: 1,
                    damage: 55,
                    attacker_instance_id,
                    target_instance_id,
                    ..Default::default()
                }
            )))
            .is_none()
        );
    }
    let observed_flags = Some(v1::ObservedHitFlags {
        strong: true,
        rapid: true,
        ..Default::default()
    });
    let f = fact(Body::DamageFloaterObserved(v1::DamageFloaterObserved {
        observed_flags,
        observation_id: 1,
        damage: 55,
        attacker_instance_id: Some(1),
        target_instance_id: Some(2),
        ..Default::default()
    }));
    let p = fact(Body::HitPresentationObserved(v1::HitPresentationObserved {
        observation_id: 2,
        skill_id: Some(7),
        ..Default::default()
    }));
    let c = fact(Body::SkillCandidate(v1::SkillCandidate {
        floater_id: 1,
        presentation_id: 2,
        rule: 1,
    }));
    assert!(o.project(&f).is_some());
    assert!(o.project(&p).is_none());
    let Some(Body::Hit(h)) = o.project(&c).unwrap().body else {
        panic!()
    };
    assert_eq!(
        (h.hit_id, h.damage, h.source_id, h.revision),
        (1, Some(55), Some(7), 2)
    );
    assert_eq!(h.observed_flags, observed_flags);
    assert!(h.flags.is_empty());
    assert!(o.project(&c).is_none());
}
