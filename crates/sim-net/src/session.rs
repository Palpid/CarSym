//! Membership of a session and the election of its coordinator.
//!
//! The node that created the session coordinates it: it owns the member list
//! and the reference clock. When it goes away, every survivor computes the same
//! successor from the same rule, the lowest node key among the members still
//! present, so no vote has to be exchanged.

use crate::protocol::{MAX_MEMBERS, NodeKey};

/// Who is in the session and who coordinates it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    pub session: u64,
    /// Grows with every change of coordinator, so a stale announcement is
    /// recognised as such.
    pub epoch: u32,
    pub coordinator: NodeKey,
    members: Vec<NodeKey>,
}

impl Membership {
    pub fn new(session: u64, coordinator: NodeKey) -> Self {
        Self {
            session,
            epoch: 0,
            coordinator,
            members: vec![coordinator],
        }
    }

    pub fn from_welcome(
        session: u64,
        epoch: u32,
        coordinator: NodeKey,
        members: &[NodeKey],
    ) -> Self {
        let mut members: Vec<NodeKey> = members.iter().copied().take(MAX_MEMBERS).collect();
        members.sort();
        members.dedup();
        Self {
            session,
            epoch,
            coordinator,
            members,
        }
    }

    pub fn members(&self) -> &[NodeKey] {
        &self.members
    }

    pub fn contains(&self, key: &NodeKey) -> bool {
        self.members.contains(key)
    }

    /// Adds a member; refused when the session is full. Returns whether it joined.
    pub fn admit(&mut self, key: NodeKey, limit: usize) -> bool {
        if self.members.contains(&key) {
            return true;
        }
        if self.members.len() >= limit.min(MAX_MEMBERS) {
            return false;
        }
        self.members.push(key);
        self.members.sort();
        true
    }

    /// Removes a member that left or went silent. When it was the coordinator,
    /// elects the successor and starts a new epoch. Returns the new coordinator
    /// when there was a change.
    pub fn remove(&mut self, key: &NodeKey) -> Option<NodeKey> {
        self.members.retain(|member| member != key);
        if *key != self.coordinator {
            return None;
        }
        let successor = elect(&self.members)?;
        self.coordinator = successor;
        self.epoch += 1;
        Some(successor)
    }

    /// Adopts an announced change of coordinator if it is newer and names a
    /// member. Anything else is ignored.
    pub fn accept_change(&mut self, epoch: u32, coordinator: NodeKey) -> bool {
        if epoch <= self.epoch || !self.contains(&coordinator) {
            return false;
        }
        self.epoch = epoch;
        self.coordinator = coordinator;
        true
    }
}

/// The deterministic successor: the lowest key among the members present.
pub fn elect(present: &[NodeKey]) -> Option<NodeKey> {
    present.iter().min().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: NodeKey = [1; 32];
    const B: NodeKey = [2; 32];
    const C: NodeKey = [3; 32];

    #[test]
    fn the_election_does_not_depend_on_order() {
        assert_eq!(elect(&[C, A, B]), Some(A));
        assert_eq!(elect(&[B, C, A]), Some(A));
        assert_eq!(elect(&[]), None);
    }

    #[test]
    fn every_survivor_elects_the_same_successor() {
        let mut views = [
            Membership::from_welcome(1, 0, C, &[A, B, C]),
            Membership::from_welcome(1, 0, C, &[C, B, A]),
        ];
        let elected: Vec<_> = views.iter_mut().map(|view| view.remove(&C)).collect();
        assert_eq!(elected, [Some(A), Some(A)]);
        assert!(
            views
                .iter()
                .all(|view| view.epoch == 1 && view.coordinator == A)
        );
    }

    #[test]
    fn losing_an_ordinary_member_keeps_the_coordinator() {
        let mut view = Membership::from_welcome(1, 0, B, &[A, B, C]);
        assert_eq!(view.remove(&A), None);
        assert_eq!((view.epoch, view.coordinator), (0, B));
        assert_eq!(view.members(), [B, C]);
    }

    #[test]
    fn a_stale_or_foreign_announcement_is_ignored() {
        let mut view = Membership::from_welcome(1, 2, A, &[A, B]);
        assert!(!view.accept_change(2, B));
        assert!(!view.accept_change(3, C));
        assert!(view.accept_change(3, B));
        assert_eq!((view.epoch, view.coordinator), (3, B));
    }

    #[test]
    fn the_session_has_a_member_limit() {
        let mut view = Membership::new(1, A);
        assert!(view.admit(B, 2));
        assert!(!view.admit(C, 2));
        assert!(view.admit(B, 2), "an existing member is not refused");
    }
}
