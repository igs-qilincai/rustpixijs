use super::*;
use crate::interface::ContractError;
use crate::interface::testing::FrameBuilder;

const UVS: [[f32; 2]; 3] = [[0.0; 2]; 3];
const POSITIONS: [[f32; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];

fn triangle(key: u64) -> ElementDesc<'static> {
    let geometry = GeometryRef::Mesh {
        positions: &POSITIONS,
        uvs: &UVS,
        indices: &[0, 1, 2],
    };
    ElementDesc::new(ElementKey(key), geometry)
}

/// The instructions of a single node.
fn write(
    write: impl FnOnce(&mut InstructionWriter) -> Result<(), ContractError>,
) -> (InstructionSet, Vec<ContractError>) {
    let mut builder = FrameBuilder::new();
    let node = builder.node();
    let root = builder.root();
    let errors = builder.write(root, |writer| {
        writer.begin_node(node);
        write(writer)
    });
    let group = builder.groups.remove(root).unwrap();
    (group.instructions, errors)
}

#[test]
fn neighboring_elements_share_an_instruction() {
    let mut builder = FrameBuilder::new();
    let (a, b) = (builder.node(), builder.node());
    let root = builder.root();
    let errors = builder.write(root, |writer| {
        writer.begin_node(a);
        writer.element(&triangle(0))?;
        writer.element(&triangle(1))?;
        writer.begin_node(b);
        writer.element(&triangle(0))?;
        writer.end_node();
        writer.custom(ElementKey(2), PipeId("p"), BlendMode::Add, Payload::new(1))?;
        writer.element(&triangle(3))
    });
    assert_eq!(errors, []);
    let set = &builder.groups.get(root).unwrap().instructions;
    assert_eq!(
        set.instructions(),
        [
            Instruction::Elements(0..3),
            Instruction::Custom(0),
            Instruction::Elements(3..4)
        ]
    );
    // The items of the outer node are found although the inner one lies in between.
    assert!(set.elements_of(NodeSlot(0)).eq([0, 1, 3]));
    assert!(set.elements_of(NodeSlot(1)).eq([2]));
    assert_eq!(set.customs()[0].payload.get::<i32>(), Some(&1));
    assert_eq!(set.customs()[0].payload.get::<u32>(), None);
}

#[test]
fn sections_are_always_nested() {
    let (set, errors) = write(|writer| {
        assert_eq!(writer.end_section(), Err(ContractError::NoOpenSection));
        assert_eq!(writer.mask_ready(), Err(ContractError::NoOpenSection));
        writer.begin_section(SectionKind::Isolated {
            blend: BlendMode::Inherit,
        })?;
        assert_eq!(writer.mask_ready(), Err(ContractError::NoOpenSection));
        writer.element(&triangle(0))
    });
    assert_eq!(errors, [ContractError::SectionLeftOpen]);
    assert_eq!(
        set.instructions(),
        [
            Instruction::Begin(SectionIndex(0)),
            Instruction::Elements(0..1),
            Instruction::End(SectionIndex(0))
        ]
    );

    // An inner node cannot end the section of an outer one.
    let mut builder = FrameBuilder::new();
    let (outer, inner) = (builder.node(), builder.node());
    let errors = builder.write(builder.root(), |writer| {
        writer.begin_node(outer);
        writer.begin_section(SectionKind::ColorMask {
            channels: [true; 4],
        })?;
        writer.begin_node(inner);
        writer.end_section()
    });
    assert_eq!(
        errors,
        [ContractError::NoOpenSection, ContractError::SectionLeftOpen]
    );
}

#[test]
fn elements_that_make_no_sense_are_left_out() {
    let mesh = |uvs: &'static [[f32; 2]], indices: &'static [u32]| {
        let geometry = GeometryRef::Mesh {
            positions: &POSITIONS,
            uvs,
            indices,
        };
        ElementDesc::new(ElementKey(0), geometry)
    };
    let wrong = [
        mesh(&UVS[..2], &[0, 1, 2]),
        mesh(&UVS, &[0, 1, 3]),
        mesh(&UVS, &[0, 1]),
        ElementDesc {
            color: ElementColor::PerVertex(&[[1.0; 4]; 2]),
            ..triangle(0)
        },
        ElementDesc {
            extras: &[0; 4],
            ..triangle(0)
        },
    ];
    let (set, errors) = write(|writer| {
        for desc in &wrong {
            assert!(writer.element(desc).is_err(), "{desc:?}");
        }
        // The key is still free.
        writer.element(&triangle(0))
    });
    assert_eq!(errors, []);
    assert_eq!(set.element_count(), 1);

    let (_, errors) = write(|writer| {
        writer.end_node();
        writer.element(&triangle(0))
    });
    assert_eq!(errors, [ContractError::NoOpenNode]);
}

#[test]
fn updates_have_to_keep_the_structure() {
    let (mut set, _) = write(|writer| writer.element(&triangle(0)));
    let slot = NodeSlot(0);
    let changes = [
        ElementDesc {
            geometry: GeometryRef::Quad {
                rect: Rectangle::EMPTY,
                uvs: [[0.0; 2]; 4],
            },
            ..triangle(0)
        },
        ElementDesc {
            geometry: GeometryRef::Mesh {
                positions: &POSITIONS,
                uvs: &UVS,
                indices: &[0, 2, 1],
            },
            ..triangle(0)
        },
        ElementDesc {
            color: ElementColor::PerVertex(&[[1.0; 4]; 3]),
            ..triangle(0)
        },
        ElementDesc {
            blend: BlendMode::Add,
            ..triangle(0)
        },
        ElementDesc {
            material: MaterialId::TWO_COLOR,
            ..triangle(0)
        },
        ElementDesc {
            extras: &[0; 3],
            ..triangle(0)
        },
        ElementDesc {
            topology: Topology::LineList,
            ..triangle(0)
        },
    ];
    let revision = set.revision();
    for desc in &changes {
        assert!(matches!(
            set.update_element(slot, desc),
            Err(ContractError::StructureChanged { .. })
        ));
    }
    assert_eq!(set.revision(), revision);
    assert_eq!(
        set.update_element(slot, &triangle(1)),
        Err(ContractError::UnknownKey(ElementKey(1)))
    );
    assert_eq!(set.update_element(slot, &triangle(0)), Ok(()));
}

#[test]
fn every_renderer_finds_out_what_it_has_missed() {
    let (mut set, _) = write(|writer| {
        writer.element(&triangle(0))?;
        writer.element(&triangle(1))
    });
    assert!(matches!(set.pending(None), PendingChanges::Everything));
    let first = set.revision();
    assert!(matches!(set.pending(Some(first)), PendingChanges::Nothing));

    set.begin_frame();
    let slot = NodeSlot(0);
    for _ in 0..2 {
        set.update_element(slot, &triangle(1)).unwrap();
        set.set_node(slot, Matrix::IDENTITY, [0; 3], 1.0, false);
        set.set_node(slot, Matrix::IDENTITY, [9; 3], 1.0, false);
    }
    let second = set.revision();
    let PendingChanges::Changes(changes) = set.pending(Some(first)) else {
        panic!("the changes are missing");
    };
    assert_eq!(changes.elements, [1]);
    assert_eq!(changes.nodes, [slot]);

    // A frame without changes keeps everyone up to date.
    set.begin_frame();
    assert!(matches!(set.pending(Some(second)), PendingChanges::Nothing));
    set.update_element(slot, &triangle(0)).unwrap();
    assert!(matches!(
        set.pending(Some(second)),
        PendingChanges::Changes(_)
    ));
    assert!(matches!(
        set.pending(Some(first)),
        PendingChanges::Everything
    ));
    let (other, _) = write(|writer| writer.element(&triangle(0)));
    assert!(matches!(
        other.pending(Some(set.revision())),
        PendingChanges::Everything
    ));
}

#[test]
fn many_keys_are_checked_and_found() {
    let (mut set, errors) = write(|writer| {
        for key in 0..1000 {
            writer.element(&triangle(key))?;
        }
        writer.element(&triangle(500))
    });
    assert_eq!(errors, [ContractError::DuplicateKey(ElementKey(500))]);
    // In any order.
    for key in (0..1000).rev().step_by(100) {
        set.update_element(NodeSlot(0), &triangle(key)).unwrap();
    }
}
