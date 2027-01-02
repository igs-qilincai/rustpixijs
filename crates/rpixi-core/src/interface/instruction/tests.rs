use super::*;
use crate::interface::ContractError;
use crate::interface::testing::FrameBuilder;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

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

fn quad(key: u64, texture: Option<TextureId>, x: f32) -> ElementDesc<'static> {
    let geometry = GeometryRef::Quad {
        rect: Rectangle::new(x, 0.0, 2.0, 3.0),
        uvs: [[x, 0.0]; 4],
    };
    ElementDesc {
        texture,
        color: ElementColor::Uniform([0.5; 4]),
        blend: BlendMode::Add,
        extras: &[1, 2, 3, 4],
        ..ElementDesc::new(ElementKey(key), geometry)
    }
}

#[test]
fn a_quad_with_the_same_key_in_another_node_is_not_updated() {
    let mut builder = FrameBuilder::new();
    let [outer, inner, empty] = [(); 3].map(|()| builder.node());
    let root = builder.root();
    let errors = builder.write(root, |writer| {
        writer.begin_node(outer);
        writer.element(&quad(0, None, 0.0))?;
        writer.begin_node(inner);
        writer.element(&quad(0, None, 1.0))?;
        writer.end_node();
        writer.begin_node(empty);
        writer.end_node();
        writer.element(&quad(1, None, 2.0))
    });
    assert_eq!(errors, []);
    let mut set = builder.groups.remove(root).unwrap().instructions;
    let first = set.revision();
    let key = ElementKey(0);
    let update = |set: &mut InstructionSet, slot| {
        set.update_quad(NodeSlot(slot), key, None, Rectangle::EMPTY, [[0.0; 2]; 4])
    };
    assert_eq!(update(&mut set, 2), Err(ContractError::UnknownKey(key)));
    assert_eq!(set.revision(), first);
    for _ in 0..2 {
        let before = set.revision();
        set.begin_frame();
        for slot in [1, 0, 1, 0] {
            update(&mut set, slot).unwrap();
        }
        let PendingChanges::Changes(changes) = set.pending(Some(before)) else {
            panic!("expected incremental changes");
        };
        assert_eq!(changes.elements, [1, 0]);
    }
}

#[test]
fn quads_can_be_updated_alone() {
    let (mut set, errors) = write(|writer| {
        writer.element(&quad(0, None, 0.0))?;
        writer.element(&quad(1, None, 1.0))?;
        writer.element(&triangle(2))
    });
    assert_eq!(errors, []);
    let (slot, seen) = (NodeSlot(0), set.revision());
    let texture = Some(TextureId::default());
    let update = |set: &mut InstructionSet, key, x| {
        let rect = Rectangle::new(x, 0.0, 2.0, 3.0);
        set.update_quad(slot, ElementKey(key), texture, rect, [[x, 0.0]; 4])
    };

    let mut other = set.clone();
    set.begin_frame();
    other.begin_frame();
    update(&mut set, 1, 5.0).unwrap();
    other.update_element(slot, &quad(1, texture, 5.0)).unwrap();
    for index in 0..3 {
        let [a, b] = [&set, &other].map(|set| format!("{:?}", set.element(index)));
        assert_eq!(a, b);
    }
    assert_eq!(set.structure_revision(), seen);

    // Listed once, whoever does it.
    set.update_element(slot, &quad(1, None, 6.0)).unwrap();
    update(&mut set, 0, 7.0).unwrap();
    update(&mut set, 1, 8.0).unwrap();
    let PendingChanges::Changes(changes) = set.pending(Some(seen)) else {
        panic!("the structure has not changed");
    };
    assert_eq!(changes.elements, [1, 0]);

    let revision = set.revision();
    let unknown = ContractError::UnknownKey(ElementKey(3));
    assert_eq!(update(&mut set, 3, 0.0), Err(unknown));
    assert!(matches!(
        update(&mut set, 2, 0.0),
        Err(ContractError::StructureChanged { .. })
    ));
    assert_eq!(set.revision(), revision);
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
    let PendingChanges::Changes(changes) = set.pending(Some(second)) else {
        panic!("the changes are missing");
    };
    assert_eq!(changes.elements, [0]);
    assert_eq!(changes.nodes, []);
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
    set.begin_frame();
    let first = set.revision();
    let keys = (0..1000).rev().step_by(100).chain([3, 4, 900]);
    for key in keys.clone() {
        set.update_element(NodeSlot(0), &triangle(key)).unwrap();
    }
    let PendingChanges::Changes(changes) = set.pending(Some(first)) else {
        panic!("the changes are missing");
    };
    assert!(
        changes
            .elements
            .iter()
            .map(|index| u64::from(*index))
            .eq(keys)
    );
    let unknown = |key| Err(ContractError::UnknownKey(ElementKey(key)));
    assert_eq!(
        set.update_element(NodeSlot(0), &triangle(1000)),
        unknown(1000)
    );

    // Nothing is left of the keys when the memory is used again.
    let mut writer = InstructionWriter::new(set);
    writer.begin_node(NodeState::new(NodeId::default()));
    for key in 1000..1100 {
        writer.element(&triangle(key)).unwrap();
    }
    let (mut set, _) = writer.finish();
    assert_eq!(set.update_element(NodeSlot(0), &triangle(50)), unknown(50));
    assert_eq!(set.update_element(NodeSlot(0), &triangle(1050)), Ok(()));
}

#[test]
fn an_update_replaces_all_vertices_of_a_mesh() {
    let (mut set, _) = write(|writer| writer.element(&triangle(0)));
    let (positions, uvs) = (POSITIONS.map(|[x, y]| [x + 1.0, y]), [[0.5; 2]; 3]);
    let desc = ElementDesc {
        geometry: GeometryRef::Mesh {
            positions: &positions,
            uvs: &uvs,
            indices: &[0, 1, 2],
        },
        ..triangle(0)
    };
    set.update_element(NodeSlot(0), &desc).unwrap();
    let geometry = set.element(0).unwrap().geometry;
    for (index, position) in positions.into_iter().enumerate() {
        assert_eq!(geometry.vertex(index), Some((position, [0.5; 2])));
    }
}

#[test]
fn sections_that_stay_as_they_are_do_not_count_as_changed() {
    let (mut set, _) = write(|writer| {
        let blend = BlendMode::Inherit;
        writer.begin_section(SectionKind::Isolated { blend })?;
        writer.end_section()
    });
    let index = SectionIndex(0);
    // Renderers never have to look for the blend mode of the node.
    let kind = &set.section(index).unwrap().kind;
    assert!(matches!(
        kind,
        SectionKind::Isolated {
            blend: BlendMode::Normal
        }
    ));

    let bounds = Bounds::new(0.0, 0.0, 1.0, 1.0);
    let followed = vec![Some(Matrix::IDENTITY)];
    let mut revisions = Vec::new();
    for _ in 0..2 {
        set.begin_frame();
        set.set_section_bounds(index, bounds.clone(), bounds.clone());
        revisions.push(set.revision());
        set.begin_frame();
        set.set_followed(index, followed.clone());
        revisions.push(set.revision());
    }
    assert!(revisions[0] < revisions[1]);
    assert_eq!(revisions[1..], [revisions[1]; 3]);
}

#[test]
fn customs_and_sections_are_listed_once_per_frame() {
    let (mut set, errors) = write(|writer| {
        for key in 0..3 {
            let pipe = PipeId("pipe");
            writer.custom(ElementKey(key), pipe, BlendMode::Normal, Payload::new(()))?;
            writer.begin_section(SectionKind::PolygonMask {
                key: ElementKey(10 + key),
                points: Vec::new(),
            })?;
            writer.end_section()?;
        }
        Ok(())
    });
    assert_eq!(errors, []);
    for _ in 0..2 {
        set.begin_frame();
        let before = set.revision();
        let slot = NodeSlot(0);
        let bounds = Bounds::new(0.0, 0.0, 1.0, 1.0);
        for _ in 0..2 {
            for key in [2, 0] {
                let payload = Payload::new(());
                set.update_custom(slot, ElementKey(key), payload).unwrap();
                let key = ElementKey(10 + key);
                set.update_polygon(slot, key, &[Point::default()]).unwrap();
            }
        }
        set.set_section_bounds(SectionIndex(0), bounds.clone(), bounds);
        let PendingChanges::Changes(changes) = set.pending(Some(before)) else {
            panic!("the changes are missing");
        };
        assert_eq!(changes.customs, [2, 0]);
        assert_eq!(changes.sections, [SectionIndex(2), SectionIndex(0)]);
    }
}
