use std::rc::Rc;

use incular_semantics::{
    ChildSemanticsConfigurationsResultBuilder, DuplicateChildSemanticsConfiguration,
    SemanticsConfiguration, SemanticsTag,
};

fn fragment(label: &str, tag: SemanticsTag) -> Rc<SemanticsConfiguration> {
    let mut configuration = SemanticsConfiguration::new();
    configuration.set_label(label);
    configuration.add_tag_for_children(tag);
    Rc::new(configuration)
}

#[test]
fn merge_up_and_sibling_groups_preserve_their_configurations_in_declared_order() {
    let first = SemanticsTag::new("1");
    let middle = SemanticsTag::new("2");
    let last = SemanticsTag::new("3");
    let configs = [
        fragment("1", first.clone()),
        fragment("2", middle),
        fragment("3", last.clone()),
    ];
    let mut result = ChildSemanticsConfigurationsResultBuilder::new();
    let mut siblings = Vec::new();
    for config in &configs {
        if config.tags_children_with(&first) || config.tags_children_with(&last) {
            siblings.push(config.clone());
        } else {
            result.mark_as_merge_up(config.clone());
        }
    }
    result.mark_as_sibling_merge_group(siblings);
    let result = result.build().unwrap();
    assert!(Rc::ptr_eq(&result.merge_up()[0], &configs[1]));
    assert_eq!(result.sibling_merge_groups().len(), 1);
    assert!(Rc::ptr_eq(
        &result.sibling_merge_groups()[0][0],
        &configs[0]
    ));
    assert!(Rc::ptr_eq(
        &result.sibling_merge_groups()[0][1],
        &configs[2]
    ));
    assert!(!configs[0].tags_children_with(&SemanticsTag::new("1")));
}

#[test]
fn dropping_or_having_identical_labels_does_not_imply_duplicate_identity() {
    let tag = SemanticsTag::new("same");
    let a = fragment("same", tag.clone());
    let b = fragment("same", tag.clone());
    let dropped = fragment("same", tag);
    let mut builder = ChildSemanticsConfigurationsResultBuilder::new();
    builder.mark_as_merge_up(b.clone());
    builder.mark_as_sibling_merge_group([a.clone()]);
    let (up, siblings) = builder.build().unwrap().into_parts();
    assert_eq!(up.len(), 1);
    assert_eq!(siblings.len(), 1);
    assert_eq!(siblings[0].len(), 1);
    assert!(Rc::ptr_eq(&up[0], &b));
    assert!(Rc::ptr_eq(&siblings[0][0], &a));
    assert_eq!(Rc::strong_count(&dropped), 1);
}

#[test]
fn the_same_instance_cannot_be_assigned_twice() {
    let config = Rc::new(SemanticsConfiguration::new());
    let error = |register_twice| {
        let mut builder = ChildSemanticsConfigurationsResultBuilder::new();
        builder.mark_as_merge_up(config.clone());
        if register_twice {
            builder.mark_as_merge_up(config.clone());
        } else {
            builder.mark_as_sibling_merge_group([config.clone()]);
        }
        builder.build().unwrap_err()
    };
    for repeated in [true, false] {
        let error = error(repeated);
        assert_eq!(error, DuplicateChildSemanticsConfiguration);
        assert_eq!(
            error.to_string(),
            "Duplicated SemanticsConfigurations. This can happen if the same \
             SemanticsConfiguration was marked twice in markAsMergeUp and/or \
             markAsSiblingMergeGroup",
        );
    }

    let mut sibling_conflict = ChildSemanticsConfigurationsResultBuilder::new();
    sibling_conflict.mark_as_sibling_merge_group([config.clone()]);
    sibling_conflict.mark_as_sibling_merge_group([config]);
    assert_eq!(
        sibling_conflict.build().unwrap_err(),
        DuplicateChildSemanticsConfiguration
    );
}
