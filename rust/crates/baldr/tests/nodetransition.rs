use baldr::*;

#[test]
fn node_transition_sizeof() {
    assert_eq!(std::mem::size_of::<NodeTransition>(), 8);
}

#[test]
fn node_transition_write_read() {
    let id = GraphId::new(1111, 2, 5555);
    let nodetrans = NodeTransition::new(id, true);
    assert_eq!(nodetrans.endnode(), id);
    assert!(nodetrans.up());
}
