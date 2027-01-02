//! Compares rendered images with the reference images in `tests/images`.
//!
//! Every graphics adapter draws a little differently, so small differences are allowed.
//! Images that differ too much are written to `target/render-tests`. Run the tests with
//! `UPDATE_IMAGES=1` to replace the reference images, and look at them afterwards.

use clai_mesh::glam::{DQuat, DVec2, DVec3, dvec3};
use clai_mesh::{Element, Mesh, primitives};
use clai_render::{Image, Mode, Reference, RenderError, Renderer, Shot, Target, View};
use clai_scene::{NodeId, Scene, Transform};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

static RENDERER: LazyLock<Renderer> = LazyLock::new(|| Renderer::new().unwrap());

fn add(scene: &mut Scene, name: &str, mesh: Mesh, at: DVec3) -> NodeId {
    let id = scene.add(name, Some(Arc::new(mesh))).unwrap();
    let transform = Transform {
        translation: at,
        ..Transform::IDENTITY
    };
    scene.set_transform(id, transform).unwrap();
    id
}

/// A box with a cylinder on top and a sphere next to it.
fn shapes() -> Scene {
    let mut scene = Scene::new();
    let block = primitives::cuboid(dvec3(1.0, 0.6, 0.6), [1; 3]).unwrap();
    add(&mut scene, "block", block, dvec3(0.0, 0.3, 0.0));
    let post = primitives::cylinder(0.12, 0.5, 24, 1, true).unwrap();
    add(&mut scene, "post", post, dvec3(-0.3, 0.85, 0.0));
    let ball = primitives::sphere(0.2, 24, 12).unwrap();
    add(&mut scene, "ball", ball, dvec3(0.75, 0.2, 0.25));
    scene
}

fn shot(views: &[View], mode: Mode) -> Shot {
    Shot {
        views: views.to_vec(),
        mode,
        size: 256,
        ..Shot::default()
    }
}

fn read_png(path: &Path) -> Option<Image> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgb).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    Some(Image {
        width: info.width,
        height: info.height,
        pixels: rgb
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
    })
}

/// Largest share of pixels that may look different. Edges fall between other pixels on
/// other adapters.
const MAX_DIFFERENT: f64 = 0.01;
/// Difference of a colour value from which on a pixel counts as different.
const TOLERANCE: u8 = 24;

fn compare(name: &str, image: &Image) {
    let file = format!("{name}.png");
    let expected_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images");
    let expected_path = expected_path.join(&file);
    if std::env::var_os("UPDATE_IMAGES").is_some() {
        std::fs::write(&expected_path, image.to_png().unwrap()).unwrap();
        return;
    }
    let expected = read_png(&expected_path);
    let problem = match &expected {
        None => "there is no reference image".to_owned(),
        Some(e) if (e.width, e.height) != (image.width, image.height) => format!(
            "the size is {}x{} instead of {}x{}",
            image.width, image.height, e.width, e.height
        ),
        Some(expected) => {
            let pairs = expected.pixels.chunks(4).zip(image.pixels.chunks(4));
            let is_different = |(a, b): &(&[u8], &[u8])| {
                let mut channels = a[..3].iter().zip(&b[..3]);
                channels.any(|(a, b)| a.abs_diff(*b) > TOLERANCE)
            };
            let count = pairs.filter(is_different).count();
            let share = count as f64 / f64::from(image.width * image.height);
            if share <= MAX_DIFFERENT {
                return;
            }
            format!("{:.1} % of the pixels are different", 100.0 * share)
        }
    };
    let directory: PathBuf = [env!("CARGO_MANIFEST_DIR"), "../../target/render-tests"]
        .iter()
        .collect();
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join(&file), image.to_png().unwrap()).unwrap();
    if expected.is_some() {
        let copy = directory.join(format!("{name}-expected.png"));
        std::fs::copy(&expected_path, copy).unwrap();
    }
    let adapter = RENDERER.description();
    panic!("{name} on {adapter}: {problem}, see target/render-tests");
}

fn check(name: &str, scene: &Scene, shot: &Shot) {
    compare(name, &RENDERER.render(scene, shot).unwrap());
}

#[test]
fn clay() {
    check("clay", &shapes(), &shot(&[View::PERSPECTIVE], Mode::Clay));
}

#[test]
fn wire() {
    check("wire", &shapes(), &shot(&[View::PERSPECTIVE], Mode::Wire));
}

#[test]
fn sheet() {
    let mut shot = shot(
        &[View::PERSPECTIVE, View::Front, View::Right, View::Top],
        Mode::Clay,
    );
    shot.size = 560;
    check("sheet", &shapes(), &shot);
}

/// The block with the post on its right side, and no ball.
fn photo() -> Reference {
    let mut image = Image {
        width: 300,
        height: 300,
        pixels: [245, 245, 240, 255].repeat(300 * 300),
    };
    for y in 0..300 {
        for x in 0..300 {
            let is_block = (50..250).contains(&x) && (150..270).contains(&y);
            let is_post = (185..235).contains(&x) && (50..150).contains(&y);
            if is_block || is_post {
                let value = (60 + x / 4) as u8;
                image.pixels[4 * (300 * y + x)..][..3].copy_from_slice(&[value, 90, 40]);
            }
        }
    }
    Reference::read(&image.to_png().unwrap()).unwrap()
}

#[test]
fn comparison_with_a_reference() {
    let shot = Shot {
        size: 480,
        ..shot(&[View::Front], Mode::Clay)
    };
    let (image, found) = RENDERER
        .render_comparison(&shapes(), &shot, &photo())
        .unwrap();
    compare("comparison", &image);
    assert!((0.6..0.8).contains(&found.score), "{found}");
    assert_eq!(found.missing.1, "top right", "{found}");

    // The image must not change the result
    let small = Shot {
        size: 64,
        ..shot.clone()
    };
    let scene = shapes();
    let (_, same) = RENDERER
        .render_comparison(&scene, &small, &photo())
        .unwrap();
    assert!((same.score - found.score).abs() < 0.02, "{same}, {found}");
    let without = clai_render::compare(&scene, None, View::Front, &photo()).unwrap();
    assert!((without.score - found.score).abs() < 0.02, "{without}");

    let shot = Shot {
        section: Some("x".parse().unwrap()),
        ..shot
    };
    let error = RENDERER.render_comparison(&scene, &shot, &photo());
    assert!(matches!(error, Err(RenderError::Comparison)));
}

#[test]
fn change() {
    let before = shapes();
    let mut after = shapes();
    let ball = after.find("ball").unwrap();
    after.remove(ball).unwrap();
    let post = primitives::cylinder(0.05, 0.9, 24, 1, true).unwrap();
    add(&mut after, "mast", post, dvec3(0.3, 1.05, 0.0));
    let shot = Shot {
        size: 480,
        ..shot(&[View::PERSPECTIVE, View::Front], Mode::Clay)
    };
    let image = RENDERER.render_change((&before, &shot), (&after, &shot));
    compare("change", &image.unwrap());

    // An empty scene is no error as long as the other one shows something
    let empty = Scene::new();
    let image = RENDERER.render_change((&empty, &shot), (&after, &shot));
    image.unwrap();
    let error = RENDERER.render_change((&empty, &shot), (&empty, &shot));
    assert!(matches!(error, Err(RenderError::Empty)));
    let shot = Shot {
        views: vec![View::Front; 5],
        ..shot
    };
    let error = RENDERER.render_change((&before, &shot), (&after, &shot));
    assert!(matches!(error, Err(RenderError::Views(4))));
}

#[test]
fn tags() {
    let mut scene = shapes();
    let block = scene.find("block").unwrap();
    let right = scene.mesh(block).unwrap();
    let right = right.select(Element::Face, &"right".parse().unwrap());
    let mut mesh = scene.mesh_mut(block).unwrap();
    mesh.add_tag(&right, "panel").unwrap();
    drop(mesh);
    let sheet = primitives::grid(DVec2::ONE, [2; 2]).unwrap();
    add(&mut scene, "sheet", sheet, dvec3(-1.2, 0.01, 0.0));
    let mut shot = shot(&[View::PERSPECTIVE], Mode::Tags);
    shot.size = 320;
    check("tags", &scene, &shot);
}

#[test]
fn normals() {
    let mut scene = shapes();
    let ball = scene.find("ball").unwrap();
    scene.mesh_mut(ball).unwrap().flip();
    check(
        "normals",
        &scene,
        &shot(&[View::PERSPECTIVE], Mode::Normals),
    );
}

/// The block is unwrapped, the post has a texture that is stretched at its sides, and the ball
/// has none.
fn textured() -> Scene {
    let mut scene = shapes();
    let block = scene.find("block").unwrap();
    let mut mesh = scene.mesh_mut(block).unwrap();
    let faces = mesh.select_all(Element::Face);
    clai_uv::unwrap(&mut mesh, &faces, &clai_uv::Options::default()).unwrap();
    drop(mesh);
    let post = scene.find("post").unwrap();
    let mut mesh = scene.mesh_mut(post).unwrap();
    let faces = mesh.select_all(Element::Face);
    let projection = clai_uv::Projection {
        shape: clai_uv::Shape::Plane,
        axis: Some(dvec3(1.0, 2.0, 1.0)),
        size: Some(0.15),
    };
    clai_uv::project(&mut mesh, &faces, &projection).unwrap();
    drop(mesh);
    scene
}

#[test]
fn textures_on_the_model() {
    let scene = textured();
    check(
        "checker",
        &scene,
        &shot(&[View::PERSPECTIVE], Mode::Checker),
    );
    let shot = shot(&[View::PERSPECTIVE], Mode::Distortion);
    check("distortion", &scene, &shot);
}

#[test]
fn textures_as_sheets() {
    let mut scene = textured();
    let shot = Shot {
        size: 560,
        ..shot(&[], Mode::Uv)
    };
    // The same texture is only shown once
    let block = scene.find("block").unwrap();
    scene.duplicate(block, "copy").unwrap();
    check("uv", &scene, &shot);

    let only = |name: &str| Shot {
        focus: vec![Target {
            object: scene.find(name).unwrap(),
            selection: None,
        }],
        ..shot.clone()
    };
    let image = RENDERER.render(&scene, &only("post")).unwrap();
    assert_eq!(image.width, image.height);
    let error = RENDERER.render(&scene, &only("ball"));
    assert!(matches!(error, Err(RenderError::NoUvs)));
    let error = RENDERER.render_change((&scene, &shot), (&scene, &shot));
    assert!(matches!(error, Err(RenderError::Layout)));
}

#[test]
fn mirrored_and_turned_objects_show_their_outside() {
    let mut scene = Scene::new();
    let block = primitives::cuboid(DVec3::ONE, [1; 3]).unwrap();
    let id = add(&mut scene, "block", block, DVec3::ZERO);
    let plain = RENDERER.render(&scene, &Shot::default()).unwrap();
    let transform = Transform {
        scale: dvec3(-1.0, 1.0, 1.0),
        rotation: DQuat::from_rotation_y(std::f64::consts::PI),
        ..Transform::IDENTITY
    };
    scene.set_transform(id, transform).unwrap();
    let mirrored = RENDERER.render(&scene, &Shot::default()).unwrap();
    let middle = |image: &Image| image.pixel(image.width / 2, image.height / 2);
    assert_eq!(middle(&plain), middle(&mirrored));
}

#[test]
fn back_sides_are_striped_in_red() {
    let mut scene = Scene::new();
    let sheet = primitives::grid(DVec2::ONE, [1; 2]).unwrap();
    add(&mut scene, "sheet", sheet, DVec3::ZERO);
    let has_red = |view| {
        let image = RENDERER.render(&scene, &shot(&[view], Mode::Clay)).unwrap();
        let mut pixels = (0..8).map(|i| image.pixel(image.width / 2 + i, image.height / 2));
        pixels.any(|[r, g, b]| r / 2 > g && r / 2 > b)
    };
    assert!(has_red(View::Bottom));
    assert!(!has_red(View::Top));
}

#[test]
fn focus_fills_the_image() {
    let scene = shapes();
    let ball = scene.find("ball").unwrap();
    let close = Shot {
        focus: vec![Target {
            object: ball,
            selection: None,
        }],
        ..shot(&[View::Front], Mode::Clay)
    };
    let image = RENDERER.render(&scene, &close).unwrap();
    // The ball has the width of the image without the margin
    let y = image.height / 2;
    let background = image.pixel(0, 2);
    assert_eq!(image.pixel(image.width - 3, y), background);
    assert_ne!(image.pixel(image.width - image.width / 14, y), background);

    let block = scene.find("block").unwrap();
    let mesh = scene.mesh(block).unwrap();
    let front = mesh.select(Element::Face, &"front".parse().unwrap());
    let part = Shot {
        focus: vec![Target {
            object: block,
            selection: Some(front),
        }],
        ..shot(&[View::Front], Mode::Clay)
    };
    let image = RENDERER.render(&scene, &part).unwrap();
    let aspect = f64::from(image.width) / f64::from(image.height);
    assert!((aspect - 1.0 / 0.6).abs() < 0.02, "{aspect}");
}

/// A cup with a thick wall next to a pipe that goes through a block.
fn hollow_shapes() -> Scene {
    let mut scene = Scene::new();
    let mut cup = primitives::cylinder(0.3, 0.6, 24, 1, true).unwrap();
    let top = cup.select(Element::Face, &"top".parse().unwrap());
    cup.delete(&top).unwrap();
    cup.solidify(0.06, 0.0).unwrap();
    add(&mut scene, "cup", cup, dvec3(-0.5, 0.3, 0.0));
    let block = primitives::cuboid(dvec3(0.5, 0.4, 0.5), [1; 3]).unwrap();
    add(&mut scene, "block", block, dvec3(0.3, 0.2, 0.0));
    let mut pipe = primitives::cylinder(0.1, 0.8, 24, 1, false).unwrap();
    pipe.solidify(0.05, 0.0).unwrap();
    add(&mut scene, "pipe", pipe, dvec3(0.3, 0.4, 0.0));
    scene
}

#[test]
fn section() {
    let mut shot = shot(&[View::PERSPECTIVE, View::Front], Mode::Clay);
    shot.section = Some("z".parse().unwrap());
    shot.size = 560;
    check("section", &hollow_shapes(), &shot);
}

#[test]
fn sections_open_the_side_towards_the_camera() {
    let scene = hollow_shapes();
    let is_cut = |view: View, section: &str, mode: Mode| {
        let shot = Shot {
            section: Some(section.parse().unwrap()),
            focus: vec![Target {
                object: scene.find("block").unwrap(),
                selection: None,
            }],
            ..shot(&[view], mode)
        };
        let image = RENDERER.render(&scene, &shot).unwrap();
        // Next to the pipe
        let [r, _, b] = image.pixel(image.width / 5, image.height * 4 / 5);
        b > r
    };
    for view in [View::Front, View::Back] {
        assert!(is_cut(view, "z", Mode::Clay), "{view}");
        assert!(is_cut(view, "z=0.1", Mode::Wire), "{view}");
        // From the side, the cut itself is not visible
        assert!(!is_cut(view, "y=0.39", Mode::Clay), "{view}");
    }
    assert!(is_cut(View::Left, "x", Mode::Clay));
    assert!(is_cut(View::Top, "y=0.1", Mode::Clay));
}

#[test]
fn sections_work_for_open_and_turned_objects() {
    let mut scene = Scene::new();
    let sheet = primitives::grid(DVec2::ONE, [3; 2]).unwrap();
    add(&mut scene, "sheet", sheet, DVec3::ZERO);
    let block = primitives::cuboid(DVec3::ONE, [1; 3]).unwrap();
    let id = add(&mut scene, "block", block, DVec3::ZERO);
    let transform = Transform {
        translation: dvec3(0.1, 0.2, 0.3),
        rotation: DQuat::from_rotation_y(0.5),
        scale: dvec3(-2.0, 1.0, 0.5),
    };
    scene.set_transform(id, transform).unwrap();
    for section in ["x", "y=0.1", "z=0.3"] {
        let shot = Shot {
            section: Some(section.parse().unwrap()),
            ..shot(&[View::PERSPECTIVE], Mode::Clay)
        };
        let image = RENDERER.render(&scene, &shot).unwrap();
        let pixels = image.pixels.as_chunks::<4>().0;
        let blue = pixels
            .iter()
            .filter(|[r, _, b, _]| b.saturating_sub(*r) > 60)
            .count();
        assert!(blue * 20 > pixels.len(), "{section}: {blue}");
        // No back sides, because the cut is closed
        let red = pixels.iter().filter(|[r, g, _, _]| r / 2 > *g).count();
        assert!(red * 100 < pixels.len(), "{section}: {red}");
    }
}

#[test]
fn problems_are_reported() {
    let render = |scene: &Scene, shot: &Shot| RENDERER.render(scene, shot).unwrap_err();
    let empty = render(&Scene::new(), &Shot::default());
    assert!(matches!(empty, RenderError::Empty));
    let mut scene = Scene::new();
    scene.add("group", None).unwrap();
    assert!(matches!(
        render(&scene, &Shot::default()),
        RenderError::Empty
    ));

    let mut shot = Shot {
        size: 4000,
        ..Shot::default()
    };
    let scene = shapes();
    assert_eq!(
        render(&scene, &shot).to_string(),
        "the size must be from 64 to 2048"
    );
    shot.size = 64;
    shot.section = Some("x=7".parse().unwrap());
    assert_eq!(
        render(&scene, &shot).to_string(),
        "the section at x=7 misses the model, which reaches from x=-0.5 to x=0.95"
    );
    shot.views.clear();
    assert!(matches!(render(&scene, &shot), RenderError::Views(9)));
    let shot = Shot {
        objects: Some(Vec::new()),
        ..Shot::default()
    };
    assert!(matches!(render(&scene, &shot), RenderError::Empty));
}

#[test]
fn extreme_sizes_can_be_drawn() {
    for scale in [1e-4, 1e5] {
        let mut scene = Scene::new();
        let block = primitives::cuboid(DVec3::splat(scale), [1; 3]).unwrap();
        // Far away from the origin single precision would not be enough
        add(&mut scene, "block", block, DVec3::splat(3e3 * scale));
        let image = RENDERER.render(&scene, &Shot::default()).unwrap();
        let middle = image.pixel(image.width / 2, image.height / 2);
        assert_ne!(middle, image.pixel(0, 0), "{scale}");
    }
}
