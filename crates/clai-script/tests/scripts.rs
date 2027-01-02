//! Tests of scripts as an agent would write them.

use clai_io::FileAccess;
use clai_mesh::Element;
use clai_mesh::glam::{DVec3, dvec3};
use clai_scene::Scene;
use clai_script::{Report, RunError, Settings, docs, inspect, run};
use std::time::{Duration, Instant};

fn try_run(scene: &mut Scene, source: &str) -> Result<Report, RunError> {
    run(scene, "test.luau", source, &Settings::default())
}

/// Runs a script in an empty scene and returns what it printed.
fn output(source: &str) -> Vec<String> {
    match try_run(&mut Scene::new(), source) {
        Ok(report) => report.log,
        Err(error) => panic!("{error}"),
    }
}

/// Runs a script that must fail and returns the message.
fn failure(source: &str) -> String {
    match try_run(&mut Scene::new(), source) {
        Ok(report) => panic!("no error, printed {:?}", report.log),
        Err(error) => error.message,
    }
}

fn center(scene: &Scene, name: &str) -> DVec3 {
    let id = scene.find(name).unwrap();
    scene.bounds([id]).unwrap().unwrap().center()
}

#[test]
fn scripts_build_scenes() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        local table_top = box("top", {1.2, 0.04, 0.6, at = {0, 0.72, 0}, anchor = "bottom"})
        local legs = {}
        for i, x in {-0.55, 0.55} do
            for j, z in {-0.25, 0.25} do
                local leg = cylinder("leg" .. (2 * i + j - 2), {r = 0.02, h = 0.72, anchor = "bottom"})
                table.insert(legs, leg:move(x, 0, z))
            end
        end
        group("table", {table_top, table.unpack(legs)}):move({5, 0, 0})
        "#,
    )
    .unwrap();
    assert_eq!(
        report.changes,
        [
            "+ top 8v 6f, closed",
            "+ leg1 .. leg4 (4x) 64v 34f, closed",
            "+ table group",
        ]
    );
    let ids: Vec<_> = scene.iter().map(|(id, _)| id).collect();
    let bounds = scene.bounds(ids).unwrap().unwrap();
    assert!(bounds.size().distance(dvec3(1.2, 0.76, 0.6)) < 1e-12);
    assert!(bounds.min.distance(dvec3(4.4, 0.0, -0.3)) < 1e-12);
}

#[test]
fn changes_are_reported_briefly() {
    let mut scene = Scene::new();
    try_run(&mut scene, r#"box("a", 1) box("b", 1) box("c", 1)"#).unwrap();
    let report = try_run(
        &mut scene,
        r#"
        get("a"):move(1, 0, 0):rename("first")
        get("b"):delete()
        get("c"):faces("top"):tag("lid")
        "#,
    )
    .unwrap();
    assert_eq!(
        report.changes,
        ["- b", "~ first was a, moved", "~ c mesh edited"]
    );
    assert!(
        try_run(&mut scene, "print(#find())")
            .unwrap()
            .changes
            .is_empty()
    );

    // Objects that are the same apart from their number share a line
    let many = r#"for i = 1, 100 do box("n" .. i, 1) box("m" .. i, {1, seg = i % 25 + 1}) end"#;
    let changes = try_run(&mut scene, many).unwrap().changes;
    assert_eq!(changes.len(), 21);
    assert_eq!(changes[0], "+ n1 .. n100 (100x) 8v 6f, closed");
    assert_eq!(changes[20], "... and 24 more objects");
}

#[test]
fn reports_are_short_texts() {
    let report = Report {
        log: vec!["hello".to_owned()],
        changes: vec!["- a".to_owned()],
        warnings: (0..12).map(|i| format!("w{i}")).collect(),
        files: vec!["a.glb".to_owned()],
    };
    let text = report.to_string();
    assert!(text.starts_with("hello\n- a\nwarning: w0\n"), "{text}");
    assert!(text.ends_with("warning: w9\n... and 2 more warnings\nwrote a.glb"));
    assert_eq!(Report::default().to_string(), "");
}

#[test]
fn scenes_and_objects_can_be_inspected() {
    let mut scene = Scene::new();
    assert_eq!(inspect::scene(&scene), "the scene is empty");
    let source = r#"
        local crate = box("crate", {1, 0.6, 0.6, at = {0, 0.3, 0}})
        crate:edges():tag("seam")
        for i = 1, 5 do
            sphere("knob" .. i, {r = 0.1, at = {0.2 * i, 0.7, 0}, parent = crate})
        end
        plane("sheet", {2, 1}):rotate({0, 90, 0})
        group("empty", {})
    "#;
    try_run(&mut scene, source).unwrap();
    let text = inspect::scene(&scene);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 5, "{text}");
    assert!(lines[0].starts_with("8 objects, "), "{text}");
    assert_eq!(lines[1], "crate 8v 6f, closed, {1, 0.6, 0.6}");
    assert!(lines[2].starts_with("  knob1 .. knob5 (5x) "), "{text}");
    // Sizes do not depend on the rotation
    assert_eq!(lines[3], "sheet 4v 1f, open, {2, 0, 1}");
    assert_eq!(lines[4], "empty group");

    let object = |name: &str| {
        let id = inspect::find(&scene, name)?;
        inspect::object(&scene, id)
    };
    let text = object("crate").unwrap();
    for part in [
        "crate 8v 6f, closed, 12 triangles\n",
        "size {1, 0.6, 0.6}, from {-0.5, 0, -0.3} to {0.5, 0.6, 0.3}\n",
        "area 3.12, volume 0.36\n",
        "faces: 6 quads\n",
        "edge tags: seam 12\n",
        "at {0, 0.3, 0}\n",
        "children:\n  knob1 .. knob5 (5x) ",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let text = object("sheet").unwrap();
    assert!(text.contains("area 2, 4 border edges\n"), "{text}");
    assert!(text.ends_with("rot {0, 90, 0}"), "{text}");
    assert_eq!(
        object("crat").unwrap_err(),
        "there is no object named 'crat', did you mean 'crate'?"
    );

    // Equal groups share their lines
    let source = r#"
        for i = 1, 40 do
            local lamp = group("lamp" .. i, {}, {at = {i, 0, 0}, rot = {0, 7 * i, 0}})
            box("lamp" .. i .. "_foot", {0.2, 0.1, 0.2 + i // 40, parent = lamp})
            for j = 1, 3 do sphere("bulb" .. i .. "_" .. j, {r = 0.1, parent = lamp}) end
        end
        for i = 1, 60 do box("size" .. i, i) end
    "#;
    let mut lamps = Scene::new();
    try_run(&mut lamps, source).unwrap();
    let text = inspect::scene(&lamps);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[1], "lamp1 .. lamp39 (39x) group, {0.2, 0.2, 0.2}");
    assert_eq!(lines[2], "  lamp1_foot 8v 6f, closed, {0.2, 0.1, 0.2}");
    assert!(lines[3].starts_with("  bulb1_1 .. bulb1_3 (3x) "), "{text}");
    assert!(lines[4].starts_with("lamp40 group"), "{text}");
    assert_eq!(lines[51..], ["... and 16 more objects"]);

    let crate_ = scene.find("crate").unwrap();
    let part = |query: &str| inspect::find_part(&scene, crate_, query);
    assert_eq!(part("top").unwrap().element(), Element::Face);
    assert_eq!(part("seam").unwrap().element(), Element::Edge);
    let error = part("lid").unwrap_err();
    assert!(error.starts_with("nothing in 'crate' has these tags, there is: "));
}

#[test]
fn failed_scripts_change_nothing() {
    let mut scene = Scene::new();
    try_run(&mut scene, r#"box("crate", 1)"#).unwrap();
    let source = r#"
        print("before")
        get("crate"):move(0, 5, 0):faces("top"):tag("lid")
        box("other", 1)
        error("stop")
    "#;
    let error = try_run(&mut scene, source).unwrap_err();
    assert_eq!(error.message, "test.luau:5: stop");
    assert_eq!(error.log, ["before"]);
    assert_eq!(scene.len(), 1);
    assert_eq!(center(&scene, "crate"), DVec3::ZERO);
    let tags = try_run(&mut scene, r#"print(get("crate"):tags().faces.lid)"#);
    assert_eq!(tags.unwrap().log, ["nil"]);
}

#[test]
fn selections_can_be_combined_and_measured() {
    let printed = output(
        r#"
        local crate = box("crate", {2, 1, 1, seg = {2, 1, 1}, at = {0, 0.5, 0}})
        local top, front = crate:faces("top"), crate:faces("front")
        print(top)
        print(#(top + front), #(crate:faces() - top), #(top:edges() * front:edges()))
        print((top:edges() * front:edges()):tag("rim"):center())
        print(top:normal(), top:size(), top:bounds().max)
        print(crate:faces("side & !front"):count())
        print(crate:edges("rim"):verts())
        crate:rotate({90, 0, 0})
        print(top:normal())
        "#,
    );
    assert_eq!(
        printed,
        [
            "2 faces of crate",
            "4 8 2",
            "{0, 1, 0.5}",
            "{0, 1, 0} 2 {1, 1, 0.5}",
            "4",
            "3 vertices of crate",
            "{0, 0, 1}",
        ]
    );
}

#[test]
fn selections_can_be_filtered() {
    let printed = output(
        r#"
        local crate = box("crate", {2, 1, 1, seg = 2, at = {0, 0.5, 0}})
        print(#crate:faces({normal = {0, 1, 0}}), #crate:faces("side", {normal = vec(0, 0, 1)}))
        print(#crate:edges{sharp = 30}, #crate:verts({y = {1, math.huge}}))
        print(crate:faces({near = {0.4, 2, 0.1}}):center())
        local top = crate:faces("top")
        print(#top:edges({sharp = 30}), #top:outline(), #top:edges({any = true, near = {0, 1, 0}}))
        print(#top:verts():faces(), #top:verts():faces({any = true}), #top:faces("top & side"))
        print(#top:grow(), #top:grow():shrink(), #top:connected(), #top:connected(30))
        print(#crate:edges({near = {1, 0.75, 0.5}}):loop(), #crate:edges({near = {1, 0.75, 0.5}}):ring())

        -- The function may use other functions and sees every element once
        local seen = 0
        local left = crate:faces():where(function(face, i)
            seen += i
            return face.center.x < 0 and face.normal.x == 0 and #get("crate"):faces() == 24
        end)
        print(#left, seen, left:bounds().max.x)
        for i, face in left:each() do assert(#face == 1 and face:size() == 0.5) end
        print(#left:each())

        local hit = crate:raycast({0.5, 9, 0.2}, {0, -2, 0})
        print(hit.face, hit.point, hit.normal, hit.distance)
        print(crate:raycast({5, 9, 0}, {0, -1, 0}))
        "#,
    );
    assert_eq!(
        printed,
        [
            "4 4",
            "24 9",
            "{0.5, 1, 0.25}",
            "8 8 1",
            "4 12 0",
            "12 4 24 4",
            "2 8",
            "8 300 0",
            "8",
            "1 face of crate {0.5, 1, 0.2} {0, 1, 0} 8",
            "nil",
        ]
    );
    for (source, expected) in [
        (
            r#"box("a", 1):faces({sharp = 30})"#,
            "faces: unknown option 'sharp', there is: normal, within, x, y, z, border, near",
        ),
        (
            r#"box("a", 1):faces({x = {1, 0}})"#,
            "faces: 'x': the smaller number comes first",
        ),
        (
            r#"box("a", 1):faces({x = 1})"#,
            "faces: 'x' must be {from, to}, got 1",
        ),
        (
            r#"box("a", 1):faces():loop()"#,
            "loop: this works on edges, not on faces",
        ),
        (
            r#"box("a", 1):faces():where("top")"#,
            "where: 'test' must be function, got \"top\"",
        ),
        (
            r#"box("a", 1):faces():where(function(f) return f.middle.x > 0 end)"#,
            "where: an element has no 'middle', there is: center, normal, size, bounds",
        ),
        (
            r#"box("a", 1):raycast({0, 0, 0}, {0, 0, 0})"#,
            "raycast: the direction must not be zero",
        ),
    ] {
        assert_eq!(failure(source), format!("test.luau:1: {expected}"));
    }
}

#[test]
fn elements_have_values_that_can_also_be_called() {
    let printed = output(
        r#"
        local crate = box("crate", {2, 1, 1, at = {0, 0.5, 0}})
        -- Agents mix up the values of elements and the functions of selections
        print(#crate:edges():where(function(e) return e:bounds().size.y > 0.5 end))
        print(#crate:edges():where(function(e) return e.bounds.size.y > 0.5 end))
        crate:faces("top"):where(function(f)
            print(f)
            print(f:center() == f.center, f:normal() == f.normal, f:size() == f.size)
            return true
        end)
        "#,
    );
    assert_eq!(
        printed,
        [
            "4",
            "4",
            "{center={0, 1, 0}, normal={0, 1, 0}, size=2}",
            "true true true",
        ]
    );
}

#[test]
fn selected_parts_can_be_edited() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        -- Lengths do not depend on the scale of the object
        local crate = box("crate", {1, 1, 1, at = {0, 1, 0}}):scale({2, 1, 1})
        local front = crate:faces("front")
        local cap, walls = front:inset(0.1):extrude(-0.05)
        cap:tag("panel")
        print(cap, walls, crate:faces("panel"):bounds().size, cap:center())
        print(#front, #crate:faces("front"), #crate:faces("rim"), #crate:faces("wall"))
        local up, side = crate:faces("top"):extrude(0.5, {dir = {1, 1, 0}})
        print(up:center(), #side)
        print(crate:faces("side & !front"):extrude(0.1, {each = true}))
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        [
            "1 face of crate 4 faces of crate {1.8, 0.8, 0} {0, 1, 0.45}",
            "1 5 4 4",
            "{0.353553, 1.85355, 0} 4",
            "3 faces of crate 12 faces of crate",
        ]
    );
    assert_eq!(report.changes, ["+ crate 32v 30f, closed"]);

    let printed = output(
        r#"
        local frame = box("frame", {1, 1, 0.1})
        print(frame:faces("front | back"):inset(0.1):bridge(), frame:stats().closed)
        local tray = box("tray", {1, 0.2, 1, seg = 2})
        tray:faces("top"):delete()
        print(tray:edges({border = true}), tray:edges({border = true}):fill())
        print(tray:faces("bottom"):dissolve(), tray:stats().faces)
        local roof = box("roof", 1)
        print(roof:faces("top"):collapse():center(), roof:stats().tris)
        local pipe = box("pipe", 0.1)
        local tip = pipe:faces("top"):extrude_along({{0, 0.5, 0}, {0, 0.5, 1}}, {twist = 90, scale = 2})
        print(tip:center(), tip:normal(), tip:size())
        print(pipe:verts():merge(), pipe:verts():merge(0.11))
        "#,
    );
    assert_eq!(
        printed,
        [
            "4 faces of frame true",
            "8 edges of tray 1 face of tray",
            "1 face of tray 18",
            "{0, 0.5, 0} 4",
            "{0, 0.5, 1} {0, 0, 1} 0.04",
            "0 vertices of pipe 2 vertices of pipe",
        ]
    );
    for (source, expected) in [
        (
            r#"box("a", 1):faces("top"):inset(0.7)"#,
            "inset: the width must be smaller than 0.5 here",
        ),
        (
            r#"box("a", 1):faces({x = {8, 9}}):extrude(1)"#,
            "extrude: the selection is empty",
        ),
        (
            r#"box("a", 1):edges():extrude(1)"#,
            "extrude: this works on faces, not on edges",
        ),
        (
            r#"box("a", 1):faces():extrude(1, {dir = {0, 1, 0}, each = true})"#,
            "extrude: use either 'dir' or 'each'",
        ),
        (
            r#"box("a", 1):faces("top"):bridge()"#,
            "bridge: needs two separate lines of border edges or two groups of faces, got 1",
        ),
    ] {
        assert_eq!(failure(source), format!("test.luau:1: {expected}"));
    }
}

#[test]
fn edges_and_vertices_can_be_bevelled() {
    let printed = output(
        r#"
        local crate = box("crate", {2, 1, 1})
        crate:edges():tag("wood")
        print(crate:edges():bevel(0.1, {seg = 4}), crate:tags().faces.wood, crate:stats().closed)
        local dice = box("dice", {1, 1, 1, at = {3, 0, 0}})
        print(dice:verts():bevel(0.2), dice:edges({sharp = 30}))
        -- The width is measured in the scene
        local slab = box("slab", {1, 1, 1, at = {6, 0, 0}}):scale(4, 1, 1)
        slab:faces("top"):outline():bevel(0.25)
        print(slab:faces("top & !bevel"):size())
        "#,
    );
    assert_eq!(
        printed,
        [
            "144 faces of crate 48 true",
            "8 faces of dice 36 edges of dice",
            "1.75"
        ]
    );
    let source = r#"print(box("a", 1):edges():bevel(3))"#;
    let report = try_run(&mut Scene::new(), source).unwrap();
    assert_eq!(report.log, ["20 faces of a"]);
    assert_eq!(
        report.warnings,
        ["bevel: only a width of 0.495 fits on a, not 3"]
    );
    assert_eq!(
        failure(r#"box("a", 1):faces():bevel(0.1)"#),
        "test.luau:1: bevel: select edges or vertices"
    );
}

#[test]
fn parts_can_be_moved_and_objects_deformed() {
    let printed = output(
        r#"
        -- Selections move in the scene, also if the object is turned and scaled
        local crate = box("crate", {1, 1, 1, at = {5, 0, 0}}):rotate({0, 0, 90}):scale(2)
        local up = crate:faces("right")
        print(up:center(), up:move({0, 1, 0}):center(), crate:bounds().size)
        print(up:scale(0.5):size(), up:scale({1, 1, 0}, {5, 0, -1}):bounds())
        local lid = box("lid", 1):faces("top")
        print(lid:rotate({0, 0, 90}, {0.5, 0.5, 0}):center())
        local hill = grid("hill", {4, 4, seg = 4}):verts({near = {0, 0, 0}})
        hill:move({0, 1, 0}, {falloff = 2})
        print(get("hill"):verts({y = {0.4, 0.6}}), get("hill"):bounds().size.y)

        local pipe = cylinder("pipe", {r = 0.1, h = 3, seg = 8, hseg = 30}):rotate({90, 0, 0})
        print(pipe:bend(180):faces("top"):normal(), pipe:faces("bottom"):center())
        -- The length counts, not the scale of the object
        local arch = box("arch", {0.1, 1, 0.1, seg = {1, 32, 1}}):scale(1, math.pi, 1)
        arch:bend(180, {toward = {0, 0, 1}})
        print(arch:faces("top"):center() - arch:faces("bottom"):center())
        local bar = box("bar", {1, 0.2, 0.2, seg = {10, 1, 1}}):twist(90, {axis = "x"})
        print(bar:faces("right"):edges():count(), bar:stats().closed)
        print(box("leg", 1):taper(0.5, {range = {0.5, 1}}):faces("top"):size())
        "#,
    );
    assert_eq!(
        printed,
        [
            "{5, 1, 0} {5, 2, 0} {2, 3, 2}",
            "1 {center={5, 2, -1}, max={5.5, 2, -1}, min={4.5, 2, -1}, size={1, 0, 0}}",
            "{0.5, 0, 0}",
            "4 vertices of hill 1",
            "{0, 0, -1} {0, 0, -1.5}",
            "{0, 0, 2}",
            "4 true",
            "0.25",
        ]
    );
    let report = try_run(&mut Scene::new(), r#"box("a", 1):bend(45)"#).unwrap();
    assert_eq!(
        report.warnings,
        [
            "bend: a has no edges between both ends and stays angular, add some with seg, hseg or \
          loop_cut first"
        ]
    );
    assert_eq!(
        failure(r#"box("a", 1):bend(45, {toward = {0, 1, 0}})"#),
        "test.luau:1: bend: the object cannot bend in the direction of its axis"
    );
}

#[test]
fn faces_can_be_divided() {
    let printed = output(
        r#"
        local post = box("post", {0.1, 1, 0.1, at = {0, 0.5, 0}})
        local upright = post:edges({near = {0.05, 0.5, 0.05}})
        print(upright:loop_cut(3):bounds().max.y, post:stats().faces)
        print(post:edges({near = {0.05, 0.5, 0.05}}):loop_cut({at = {0.1, 0.9}}), post:stats().faces)
        local crate = box("crate", {1, 1, 1, at = {3, 0, 0}})
        print(crate:faces("front | top"):cut({3, 0, 0}, {1, 0, 0}), crate:stats().faces)
        print(crate:cut({3.25, 0, 0}, {1, 0, 0}, {keep = "back"}))
        print(crate:bounds().max.x, crate:stats().closed, crate:tags().faces.fill)
        print(crate:cut({3, 0, 0}, {1, 0, 0}, {keep = "front", fill = false}))
        print(crate:stats().closed, crate:faces():triangulate():count(), crate:faces():to_quads())
        local ball = sphere("ball", {r = 1})
        print(ball:faces("upper"):split(), ball:faces("lower"):connected())
        local frame = box("frame", {1, 1, 0.5})
        print(frame:faces("front | back"):inset(0.2):bridge({seg = 3}))
        "#,
    );
    assert_eq!(
        printed,
        [
            "0.75 18",
            "8 edges of post 26",
            "2 edges of crate 8",
            "4 edges of crate 1 face of crate",
            "3.25 true 1",
            "4 edges of crate 0 faces of crate",
            "false 10 5 faces of crate",
            "256 faces of ball 256 faces of ball",
            "12 faces of frame",
        ]
    );
    for (source, expected) in [
        (
            r#"box("a", 1):edges():loop_cut(0)"#,
            "loop_cut: 'count' must be from 1 to 1000",
        ),
        (
            r#"box("a", 1):edges():loop_cut({at = {0.5, "x"}})"#,
            "loop_cut: 'at' must be number or list of numbers, got a list with 2 entries",
        ),
        (
            r#"box("a", 1):cut({2, 0, 0}, {1, 0, 0})"#,
            "cut: the plane does not cut any of the faces",
        ),
        (
            r#"box("a", 1):cut({0, 0, 0}, {1, 0, 0}, {keep = "left"})"#,
            "cut: 'keep' must be \"both\" or \"front\" or \"back\", got \"left\"",
        ),
    ] {
        assert_eq!(failure(source), format!("test.luau:1: {expected}"));
    }
}

#[test]
fn transforms_work_as_documented() {
    let printed = output(
        r#"
        local arm = box("arm", {1, 1, 1, at = {2, 0, 0}, rot = {0, 90, 0}})
        print(arm:rotation(), arm:position())
        arm:rotate({0, 90, 0}, {0, 0, 0})
        print(arm:position())
        arm:rotation({10, 20, 30})
        print(arm:rotation())
        local hand = box("hand", {0.1, at = {0, 1, 0}, parent = arm})
        arm:rotation({0, 0, 0}):position(vec(1, 0, 0)):scale(2)
        print(hand:bounds().center, hand:parent())
        hand:unparent()
        print(hand:bounds().center, hand:parent())
        "#,
    );
    assert_eq!(
        printed,
        [
            "{0, 90, 0} {2, 0, 0}",
            "{0, 0, -2}",
            "{10, 20, 30}",
            "{1, 2, 0} arm (8v 6f)",
            "{1, 2, 0} nil",
        ]
    );
}

#[test]
fn new_objects_fit_below_any_parent() {
    let printed = output(
        r#"
        local arm = box("arm", 1):rotate({0, 0, 30}):scale({3, 1, 1})
        local hand = box("hand", {1, rot = {0, 0, 45}, at = {1, 0, 0}, parent = arm})
        print(hand:position(), hand:parent():name())
        print(select(2, pcall(function() hand:unparent() end)) ~= nil)
        "#,
    );
    assert_eq!(printed, ["{1, 0, 0} arm", "true"]);
}

#[test]
fn vectors_keep_the_written_numbers() {
    let mut scene = Scene::new();
    try_run(&mut scene, r#"box("a", 1):position(vec(0.1, 0.2, -1e-3))"#).unwrap();
    let id = scene.find("a").unwrap();
    let position = scene.node(id).unwrap().transform().translation;
    assert_eq!(position, dvec3(0.1, 0.2, -1e-3));
}

#[test]
fn the_main_option_can_come_from_a_variable() {
    let printed = output(
        r#"
        local list, vector = {1, 2, 3}, vec(1, 2, 3)
        print(box("a", {list, at = {1, 0, 0}}):bounds().size, box("b", {vector}):bounds().size)
        print(box("c", list):bounds().size, box("d", {size = vector}):bounds().size)
        print(plane("e", {{1, 2}, at = {0, 1, 0}}):bounds().size, box("f", {2, seg = 2}):bounds().size)
        "#,
    );
    assert_eq!(
        printed,
        [
            "{1, 2, 3} {1, 2, 3}",
            "{1, 2, 3} {1, 2, 3}",
            "{1, 0, 2} {2, 2, 2}",
        ]
    );
    assert_eq!(
        failure("box('a', {{1, 2}, at = {1, 0, 0}})"),
        "test.luau:1: box: 'size' must be {x, y, z} or number, got a list with 2 entries"
    );
}

#[test]
fn print_shows_values_readably() {
    let printed = output(
        r#"
        print("text", 0.1 + 0.2, true, nil, vec(1, 2.5, 3))
        print({1, 2, name = "x", list = {{}, {a = 1}}})
        print(box("crate", 1):bounds())
        print(box("other", 1), find("*"))
        "#,
    );
    assert_eq!(
        printed,
        [
            "text 0.3 true nil {1, 2.5, 3}",
            r#"{1, 2, list={{}, {a=1}}, name="x"}"#,
            "{center={0, 0, 0}, max={0.5, 0.5, 0.5}, min={-0.5, -0.5, -0.5}, size={1, 1, 1}}",
            "other (8v 6f) {crate (8v 6f), other (8v 6f)}",
        ]
    );
}

#[test]
fn errors_explain_what_to_do() {
    for (source, expected) in [
        (
            "\ncube('a', 1)",
            "2: unknown name 'cube', did you mean 'box'?",
        ),
        (
            "cilinder('a')",
            "1: unknown name 'cilinder', did you mean 'cylinder'?",
        ),
        (
            "box('a')",
            "1: box: option 'size' is missing ({x, y, z} or number): width, height and depth",
        ),
        (
            "box()",
            "1: box: value 'name' is missing (text): unique name of the object",
        ),
        (
            "box('a', {1, 2})",
            "1: box: 'size' must be {x, y, z} or number, got a list with 2 entries",
        ),
        (
            "box('a', {1, 2, 3, size = 2})",
            "1: box: 'size' is given twice",
        ),
        (
            "box('a', 'big')",
            "1: box: 'size' must be {x, y, z} or number, got \"big\"",
        ),
        ("box('a', -1)", "1: box: the size must be larger than zero"),
        (
            "box('a', {1, seg = 1.5})",
            "1: box: 'seg' must be whole number or {x, y, z}, got 1.5",
        ),
        (
            "box('a', {1, 1, 1, anchor = 'left'})",
            "1: box: 'anchor' must be \"center\" or \"bottom\" or \"top\", got \"left\"",
        ),
        (
            "cylinder('a', {radius = 1, h = 1})",
            "1: cylinder: unknown option 'radius', did you mean 'r'?",
        ),
        (
            "sphere('a', {1})",
            "1: sphere: the options need names: sphere(name, {r, seg=32, rings=16, at={0, 0, 0}, rot={0, 0, 0}, [parent], anchor=\"center\"}) -> object",
        ),
        (
            "box('a', 1) box('a', 1)",
            "1: box: there is already an object named 'a'",
        ),
        (
            "box('crate', 1) get('crete')",
            "1: get: there is no object named 'crete', did you mean 'crate'?",
        ),
        (
            "box('a', 1):grow()",
            "1: object has no function 'grow', but selections have it: object:faces():grow",
        ),
        (
            "box('a', 1):faces():duplicate('b')",
            "1: selection has no function 'duplicate', but objects have it",
        ),
        (
            "box('a', 1):explode(1)",
            "1: object has no function 'explode', there is: name, rename, move, rotate, scale, position, rotation, parent, unparent, children, duplicate, delete, flip, bounds, stats, tags, faces, edges, verts, raycast, cut, subtract, \
             union, intersect, place_on, attach, align, snap, subdivide, shade, opening, level, bend, twist, taper, wrap, mirror, array, array_around, array_along, pivot, join, instance, unlink, solidify, unwrap, project, apply, repair, reduce, hulls",
        ),
        (
            "box('a', 1).move({1, 0, 0})",
            "1: move: write a colon before the name: object:move(...)",
        ),
        (
            "box('a', 1):translate({1, 0, 0})",
            "1: object has no function 'translate', did you mean 'move'?",
        ),
        (
            "box('a', 1):move(1)",
            "1: move: 'by' must be {x, y, z}, got 1",
        ),
        // The reference only names these functions, so errors explain how to call them
        (
            "box('a', 1):twist()",
            "1: twist: value 'degrees' is missing (number): angle between both ends\nusage: object:twist(degrees, {axis=\"y\", [range]}) -> object",
        ),
        (
            "box('a', 1):taper(0.5, {along = 'x'})",
            "1: taper: unknown option 'along', there is: axis, range\nusage: object:taper(factor, {axis=\"y\", [range]}) -> object",
        ),
        (
            "box('a', 1):taper(1, {}, 2)",
            "1: taper: too many values, it takes 2: object:taper(factor, {axis=\"y\", [range]}) -> object",
        ),
        (
            "box('a', 1).twist(90)",
            "1: twist: write a colon before the name: object:twist(...)\nusage: object:twist(degrees, {axis=\"y\", [range]}) -> object",
        ),
        (
            "box('a', 1):faces():twist(90)",
            "1: selection has no function 'twist', but objects have it\nusage: object:twist(degrees, {axis=\"y\", [range]}) -> object",
        ),
        (
            "box('a', 1):merge()",
            "1: object has no function 'merge', but selections have it: object:faces():merge\nusage: selection:merge([distance]) -> selection",
        ),
        (
            "twist(box('a', 1), 90)",
            "1: unknown name 'twist'\nusage: object:twist(degrees, {axis=\"y\", [range]}) -> object",
        ),
        (
            "box('a', 1):faces('tpo')",
            "1: faces: no face of 'a' has the tag 'tpo', did you mean 'top'?",
        ),
        (
            "box('a', 1):edges('top')",
            "1: edges: no edge of 'a' has the tag 'top', but faces have it: faces(\"top\"):edges()",
        ),
        (
            "box('a', 1):faces('top |')",
            "1: faces: cannot read the tag query 'top |': a tag name is missing",
        ),
        (
            "local a = box('a', 1) a:delete() a:move(1, 0, 0)",
            "1: move: the object was deleted",
        ),
        (
            "local a = box('a', 1) return a:faces() + a:edges()",
            "1: +: cannot combine faces with edges",
        ),
        (
            "return box('a', 1):faces() + box('b', 1):faces()",
            "1: +: the selections belong to different objects",
        ),
        (
            "group('g'):faces()",
            "1: faces: 'g' is a group without a mesh",
        ),
        (
            "mesh('m', {verts = {{0, 0, 0}, {1, 0}}, faces = {}})",
            "1: mesh: 'verts': entry 2 must be {x, y, z}, got a list with 2 entries",
        ),
        (
            "mesh('m', {verts = {{0, 0, 0}}, faces = {{0, 1, 2}}})",
            "1: mesh: face 1 uses point 0, but the points are numbered 1 to 1",
        ),
        (
            "grid('g', {1, 1, seg = 100000})",
            "1: grid: this would create 10000000000 faces, the limit is 4000000",
        ),
        (
            "local x = nil\nprint(x.y)",
            "2: attempt to index nil with 'y'",
        ),
    ] {
        assert_eq!(failure(source), format!("test.luau:{expected}"), "{source}");
    }
    let syntax = failure("box('a', 1\nbox('b', 1)");
    assert!(syntax.starts_with("test.luau:2: "), "{syntax}");
}

#[test]
fn errors_can_be_caught() {
    let printed = output(
        r#"
        local ok, message = pcall(function() box("a", -1) end)
        print(ok, string.find(tostring(message), "larger than zero") ~= nil)
        box("a", 1)
        "#,
    );
    assert_eq!(printed, ["false true"]);
}

#[test]
fn sandbox_has_no_way_out() {
    for name in [
        "io",
        "require",
        "loadstring",
        "dofile",
        "getfenv",
        "package",
    ] {
        let message = failure(&format!("return {name}"));
        assert!(message.contains("unknown name"), "{name}: {message}");
    }
    let printed = output("print(os.execute, os.remove, os.getenv, os.exit)");
    assert_eq!(printed, ["nil nil nil nil"]);
    assert!(failure("string.format = nil").contains("readonly"));
    // Nothing is left behind for the next script
    let mut scene = Scene::new();
    try_run(&mut scene, "secret = 1 print(secret)").unwrap();
    assert!(try_run(&mut scene, "print(secret)").is_err());
}

#[test]
fn limits_stop_scripts() {
    let run = |source: &str, settings: Settings| {
        let start = Instant::now();
        let error = run(&mut Scene::new(), "test.luau", source, &settings).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5));
        error.message
    };
    let short = Settings {
        time_limit: Duration::from_millis(50),
        ..Settings::default()
    };
    let expected = "test.luau:1: stopped after 0.05 s, is there an endless loop?";
    assert_eq!(run("while true do end", short.clone()), expected);
    // Catching the error does not help
    let stubborn = "while true do pcall(function() while true do end end) end";
    assert_eq!(run(stubborn, short.clone()), expected);
    let slow = r#"for i = 1, 1e9 do sphere("s" .. i, {r = 1}) end"#;
    assert!(run(slow, short.clone()).contains("stopped after"));
    let pattern = r#"string.find(string.rep("a", 1e5), string.rep("a*", 100) .. "b")"#;
    assert!(run(pattern, short).contains("stopped after"));

    let small = Settings {
        memory_limit: 8 << 20,
        ..Settings::default()
    };
    let expected = "the script needs more than 8 MB of memory";
    let growing = "local t = {} while true do table.insert(t, {}) end";
    assert_eq!(run(growing, small.clone()), expected);
    assert_eq!(run(r#"string.rep("x", 1e8)"#, small.clone()), expected);
    let chatty = r#"while true do print(string.rep("x", 1000)) end"#;
    assert_eq!(
        run(chatty, small),
        "test.luau:1: print: more than 64 KB of output"
    );
}

#[test]
fn files_are_written_only_after_success() {
    let directory = std::env::temp_dir().join(format!("clai-files-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let settings = Settings {
        files: Some(FileAccess::new(&directory, &[]).unwrap()),
        ..Settings::default()
    };
    let mut scene = Scene::new();
    let mut run = |source: &str| run(&mut scene, "test.luau", source, &settings);

    let source = r#"box("a", 1) export("out/a.gltf") error("stop")"#;
    run(source).unwrap_err();
    assert!(!directory.join("out").exists());

    let source = r#"box("a", 1) box("b", 1) export("out/a.gltf") export("b.obj", {"b"})"#;
    let report = run(source).unwrap();
    assert_eq!(report.files, ["out/a.gltf", "out/a.bin", "b.obj"]);
    assert!(directory.join("out/a.bin").is_file());

    // Two objects end up in a group, one does not
    let source = r#"
        local both, single = import("out/a.gltf"), import("b.obj")
        print(both, #both:children(), single)
    "#;
    let report = run(source).unwrap();
    assert_eq!(report.log, ["a_3 (group) 2 b_3 (8v 6f)"]);
    assert_eq!(report.changes.len(), 4);

    std::fs::write(
        directory.join("odd.obj"),
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\nl 1 2",
    )
    .unwrap();
    let report = run(r#"import("odd.obj")"#).unwrap();
    assert_eq!(
        report.warnings,
        ["odd.obj: 1 points, lines or curved surfaces skipped"]
    );

    let source = r#"
        local wall = box("wall", 1)
        wall:faces("top"):tag("mat.stone")
        export("wall.stl", wall)
        export("wall.obj", wall)
    "#;
    let report = run(source).unwrap();
    assert_eq!(
        report.warnings,
        ["wall.stl: the format cannot store materials"]
    );
    assert_eq!(report.files, ["wall.stl", "wall.obj", "wall.mtl"]);

    // A file for a program has other axes and another unit
    let source = r#"
        local sign = box("sign", {1, 2, 0.5, at = {0, 1, 3}})
        export("sign.obj", sign, {app = "unreal"})
        local function show(object)
            local bounds = object:bounds()
            print(bounds.center, bounds.size)
        end
        show(import("sign.obj", {app = "unreal"}))
        show(import("sign.obj", {up = "z", unit = 1}))
        export("sign.stl", "sign", {up = "y", unit = 0.0254})
        show(import("sign.stl", {up = "y", unit = 0.0254}))
    "#;
    let same = "{0, 1, 3} {1, 2, 0.5}";
    assert_eq!(
        run(source).unwrap().log,
        [same, "{300, 100, 0} {50, 200, 100}", same]
    );

    for (source, expected) in [
        (
            r#"export("a.glb", {}, {up = "z"})"#,
            "export: the format itself defines the axes and the unit, leave 'up' and 'unit' out",
        ),
        (
            r#"export("a.fbx", {}, {unit = 0})"#,
            "export: 'unit' must be from 0.000001 to 1000000",
        ),
        (
            r#"export("../a.glb")"#,
            "export: '../a.glb' is outside the allowed directories, start clai with --allow to add one",
        ),
        (
            r#"export("a.txt")"#,
            "export: 'a.txt' has no supported extension: .glb, .gltf, .obj, .fbx, .usd, .usda, .usdc, .usdz, .dae, .stl, .ply, .3mf",
        ),
        (
            r#"export("a.glb", {"zz"})"#,
            "export: 'objects': there is no object named 'zz'",
        ),
        (r#"import("a.glb")"#, "import: there is no file 'a.glb'"),
    ] {
        let error = run(source).unwrap_err().message;
        assert_eq!(error, format!("test.luau:1: {expected}"));
    }
    std::fs::remove_dir_all(&directory).unwrap();
    assert!(failure(r#"box("a", 1) export("a.glb")"#).contains("not available"));
}

#[test]
fn results_are_reproducible() {
    let source = "print(math.random(), math.random(1000))";
    assert_eq!(output(source), output(source));
}

#[test]
fn docs_find_topics_and_functions() {
    let reference = docs::reference();
    for expected in [
        "Y is up",
        // Options that all shapes have are only there once
        "\n  ... stands for at={0, 0, 0}, rot={0, 0, 0}, [parent]\n",
        "\n  cylinder(name, {r, h, seg=32, hseg=1, caps=true, ..., anchor=\"center\"}) - A cylinder",
        "\n  selection:tag(tag) - Adds a tag\n",
        "\n  selection:delete() -> nothing - ",
        "\n  each: every face separately",
    ] {
        assert!(reference.contains(expected), "{expected}\n{reference}");
    }
    // Means something else for each shape
    assert!(!reference.contains("\n  size: "), "{reference}");
    // Special functions are named, and their topic explains them
    for line in [
        "\n  deform (object:bend/twist/taper/wrap) - Deform whole objects",
        "\n  place (distribute, layout, object:place_on/attach/align/snap, selection:closest) - ",
    ] {
        assert!(reference.contains(line), "{reference}");
    }
    assert!(!reference.contains("object:bend("), "{reference}");
    let help = docs::lookup("deform").unwrap();
    assert!(
        help.contains("\nobject:bend(degrees, {[toward], "),
        "{help}"
    );
    assert_eq!(help.matches("Example:").count(), 4);
    // The topic shows more than the single functions do
    let help = docs::lookup("building").unwrap();
    assert!(help.contains("\nHow they work together:\n    local plan = {{-3, -2}, "));
    assert!(!docs::lookup("wall").unwrap().contains("work together"));
    let help = docs::lookup("object:rotate").unwrap();
    assert!(help.starts_with("object:rotate(degrees, [around]) -> object\n"));
    assert!(help.contains("Example:"));
    let help = docs::lookup("selection:rotate()").unwrap();
    assert!(help.starts_with("selection:rotate(degrees, [around], {falloff=0}) -> selection\n"));
    // Objects and selections both have it
    assert_eq!(
        docs::lookup("faces").unwrap().matches("Example:").count(),
        2
    );
    assert!(docs::lookup("basics").unwrap().contains("Y is up"));
    assert!(docs::lookup("shapes").unwrap().contains("torus(name,"));
    let error = docs::lookup("cube").unwrap_err();
    assert_eq!(error, "nothing found for 'cube', did you mean 'box'?");
    let two = docs::lookup("box, sphere").unwrap();
    assert!(two.contains("box(name,") && two.contains("sphere(name,"));
    // What several functions have in common is explained once
    assert_eq!(two.matches("  parent: object").count(), 1);
    assert_eq!(two.matches("  r: number").count(), 1);
    // Words that are no names are searched in the descriptions
    let found = docs::lookup("write objects file").unwrap();
    assert!(found.starts_with("export(path, [objects], {"), "{found}");
    assert!(docs::lookup("hyperspace").is_err());
}

#[test]
fn objects_are_combined() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        local crate = box("crate", {1, 1, 1, at = {3, 0.5, 0}, rot = {0, 90, 0}})
        local lid = crate:faces("top"):tag("lid")
        local drills = {}
        for i, z in {-0.25, 0.25} do
            drills[i] = cylinder("drill" .. i, {r = 0.1, h = 2, seg = 16, at = {3, 0.5, z}})
        end
        sphere("bulb", {r = 0.02, parent = "drill1"})
        local holes = crate:subtract(drills)
        print(#holes, #crate:faces("cut"), #(lid * crate:faces("lid")), crate:stats().closed)
        print(#holes:outline():bevel(0.01), #find("drill*"), get("bulb"):parent())
        print(get("bulb"):bounds().center)

        local cup = cylinder("cup", {r = 0.2, h = 0.2, seg = 16})
        local grip = box("grip", {0.3, 0.05, 0.05, at = {0.2, 0, 0}})
        grip:faces():tag("grip")
        print(#cup:union("grip", {keep = true}), #cup:faces("grip"), #find("grip"))
        cup:intersect(grip, {keep = true})
        print(cup:stats().volume)
        "#,
    )
    .unwrap();
    assert_eq!(report.log[0], "32 32 1 true");
    assert_eq!(report.log[1], "64 0 nil");
    assert_eq!(report.log[2], "{3, 0.5, -0.25}");
    assert_eq!(report.log[3], "5 5 1");
    let volume: f64 = report.log[4].parse().unwrap();
    assert!((volume - 0.3 * 0.05 * 0.05).abs() < 1e-6, "{volume}");
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    let report = try_run(
        &mut scene,
        r#"
        local block = box("block", 1)
        block:subtract({box("far", {1, 1, 1, at = {5, 0, 0}}), box("near", {1, 1, 1, at = {0.5, 0, 0}})})
        block:union(box("core", {0.1, 0.1, 0.1, at = {-0.25, 0, 0}}))
        "#,
    );
    assert_eq!(
        report.unwrap().warnings,
        [
            "'far' cuts nothing out of 'block'",
            "'core' adds nothing to 'block', it is inside"
        ]
    );
}

#[test]
fn objects_are_mirrored() {
    let printed = output(
        r#"
        -- The plane is relative to the parent
        local car = group("car"):move({10, 0, 0})
        local body = box("body", {1, 1, 4, at = {0.5, 1, 0}, parent = car, rot = {0, 180, 0}})
        body:faces("left"):tag("door")
        print(body:mirror("x"), body:bounds().center, body:bounds().size, body:stats().closed)
        print(#body:faces("door"), body:tags().faces.right)
        body:mirror("-z", {at = -1})
        print(body:bounds().min, body:bounds().max)

        -- Separate objects with everything below them, also for groups
        local arm = group("arm", {box("hand", {0.1, 0.2, 0.3, at = {1, 2, 0}, rot = {0, 30, 0}})})
        local other = arm:mirror("x", {name = "arm2"})
        print(other, other:children(), get("arm2.hand"):bounds().center)
        print(other:children()[1]:stats().volume)
        local _, wheel = pcall(function() return box("wheel1", 1):move({2, 0, 0}):mirror("y", {at = 1, name = "wheel2"}) end)
        print(wheel, wheel:position())
        "#,
    );
    assert_eq!(
        printed,
        [
            "body (12v 10f) {10, 1, 0} {2, 1, 4} true",
            "2 nil",
            "{9, 0.5, -2} {11, 1.5, 0}",
            "arm2 (group) {arm2.hand (8v 6f)} {-1, 2, 0}",
            "0.006",
            "wheel2 (8v 6f) {2, 2, 0}",
        ]
    );
}

#[test]
fn objects_are_repeated() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        box("bolt3", 0.1)
        local bolts = box("bolt1", {0.1, at = {1, 0, 0}}):array(3, {0, 0.5, 0})
        print(bolts, bolts[3]:position())
        local posts = box("post", {0.1, 1, 0.2, at = {2, 0, 0}}):array_around(4)
        print(#posts, posts[2]:position(), posts[2]:rotation())
        local steps = box("step", {1, at = {3, 0, 0}})
            :array_around(3, {axis = "z", around = {2, 0, 0}, angle = 180, rise = 2})
        print(steps[2]:position(), steps[3]:position())

        local path = {{0, 0, 0}, {4, 0, 0}, {4, 0, 4}}
        local fence = box("fence1", {0.1, 1, 0.1, at = {9, 9, 9}}):array_along(path, {distance = 1.1})
        print(#fence, fence[1]:position(), fence[3]:rotation().y, fence[8]:position())
        print(#box("lamp", 1):array_along(path, {count = 5, closed = true, smooth = true, turn = "none"}))
        print(box("single", 1):array(1, {1, 0, 0}))
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        [
            "{bolt1 (8v 6f), bolt2 (8v 6f), bolt4 (8v 6f)} {1, 1, 0}",
            "4 {0, 0, -2} {0, 90, 0}",
            "{2, 1, 2} {1, 0, 4}",
            "8 {0, 0, 0} 90 {4, 0, 4}",
            "5",
            "{single (8v 6f)}",
        ]
    );
    // Numbers as names keep the reply short
    assert_eq!(report.changes[0], "+ bolt3 .. bolt4 (4x) 8v 6f, closed");
    assert_eq!(report.changes.len(), 10, "{:?}", report.changes);

    let printed = output(
        r#"
        local beam = box("beam", {1, 0.1, 0.1, at = {5, 0, 0}})
        box("sign", {0.1, parent = beam})
        print(beam:array(5, {1, 0, 0}, {join = true}), beam:bounds().max, #beam:children())
        print(beam:stats().closed, #find("*"))
        -- A sixth of a pipe becomes the whole one
        local pipe = cylinder("pipe", {r = 1, h = 1, seg = 24, caps = false, at = {0, 0, 3}})
        pipe:cut({0, 0, 3}, {1, 0, 0}, {keep = "front", fill = false})
        pipe:cut({0, 0, 3}, {-0.5, 0, 3 ^ 0.5 / 2}, {keep = "front", fill = false})
        print(#pipe:faces(), pipe:array_around(6, {around = {0, 0, 3}, join = true}))
        print(#pipe:edges({border = true}))
        -- Cutters can come from an array
        local plate = box("plate", {1, 0.1, 1})
        print(#plate:subtract(box("slot", {0.1, 1, 0.5, at = {-0.3, 0, 0}}):array(3, {0.3, 0, 0})))
        "#,
    );
    assert_eq!(
        printed,
        [
            "beam (24v 22f) {9.5, 0.05, 0.05} 1",
            "true 2",
            "4 pipe (48v 24f)",
            "48",
            "12",
        ]
    );
}

#[test]
fn instances_are_edited_together() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        local window = box("window1", {1, 1, 0.1})
        local other = window:instance("window2"):move({2, 0, 0}):scale({2, 1, 1})
        local copy = window:duplicate("copy")
        other:faces("front"):inset(0.1):tag("glass")
        print(window:faces("glass"):bounds().size.x, other:faces("glass"):bounds().size.x, copy:stats().faces)
        local row = box("post1", {0.1, 1, 0.1, at = {0, 3, 0}}):array(4, {1, 0, 0}, {linked = true})
        row[2]:delete()
        row[4]:unlink():faces("top"):extrude(1)
        row[1]:faces("bottom"):extrude(1)
        for _, post in {row[1], row[3], row[4]} do print(post:bounds().min.y, post:bounds().max.y) end
        local twin = row[1]:mirror("x", {at = -1, name = "twin", linked = true})
        twin:faces("right"):tag("inner")
        print(twin:faces("inner"):center(), row[3]:faces("inner"):center())
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        [
            "0.9 1.8 6",
            "1.5 3.5",
            "1.5 3.5",
            "2.5 4.5",
            "{-2.05, 3, 0} {2.05, 3, 0}",
        ]
    );
    assert_eq!(report.changes[0], "+ window1 12v 10f, closed, linked");
    let post = scene.find("post1").unwrap();
    let text = inspect::object(&scene, post).unwrap();
    assert!(
        text.ends_with("edits also change:\n  post3\n  twin"),
        "{text}"
    );
}

#[test]
fn surfaces_are_thickened() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        -- The thickness is in scene units, whatever the scale
        local tray = box("tray", {1, at = {0, 1, 0}}):scale({2, 1, 1})
        tray:faces("top"):delete()
        local inside, rim = tray:solidify(0.1)
        print(#inside, #rim, tray:stats().volume, tray:bounds().size)
        print(#tray:faces("inside"), rim:center())
        plane("sheet", 1):solidify(0.5, {side = "outside"})
        print(get("sheet"):bounds().min.y, get("sheet"):bounds().max.y)
        box("crate", 1):solidify(0.1, {side = "center"})
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        ["5 4 0.704 {2, 1, 1}", "5 {0, 1.5, 0}", "0 0.5",]
    );
    assert_eq!(
        report.warnings,
        [
            "solidify: 'crate' has no opening, so its inside cannot be seen. Delete faces first if \
          there should be one"
        ]
    );
}

#[test]
fn outlines_become_objects() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        print(rect({2, 1}), #circle(1), #rect(1, {r = 0.1}), circle(1, {seg = 4, at = {1, 0}})[1])
        print(#fillet({{0, 0}, {1, 0}, {1, 1}}, {0, 0.1, 0}, {closed = false, steps = 2}))
        -- The depth alone, and one hole without a list around it
        print(shape("plate", rect({0.2, 0.1}), 0.01):bounds().size)
        local washer = shape("washer", circle(0.01), {depth = 0.002, holes = circle(0.005), anchor = "bottom"})
        print(washer:tags().faces, washer:bounds().min.y)
        -- By hand, also with a third value
        local star = {}
        for i = 1, 10 do
          local angle, r = math.rad(36 * i), if i % 2 == 0 then 1 else 0.5
          star[i] = {r * math.cos(angle), r * math.sin(angle), 0}
        end
        print(shape("star", star, {depth = 0}):stats().faces)

        local rail = sweep("rail", rect(0.1), {{0, 0, 0}, {1, 0, 0}, {1, 1, 0}}, {at = {0, 0, 5}})
        print(rail:bounds().min, rail:stats().volume, rail:faces("end"):center())
        local tube = pipe("tube", {{0, 0, 0}, {1, 0, 0}, {1, 1, 0}}, {r = 0.1, wall = 0.02, seg = 8, steps = 3})
        print(tube:tags().faces, tube:stats().closed)
        pipe("wire", {{0, 0, 0}, {1, 0, 0}, {1, 0.01, 0}}, {r = 0.001, bend = 0.05, seg = 6})
        local bottle = lathe("bottle", {{0.05, 0}, {0.05, 0.1}, {0.02, 0.15}}, {smooth = true, steps = 4})
        print(bottle:tags().faces, bottle:bounds().size.y)
        print(loft("duct", {{rect(1)}, {circle(0.5), at = {0, 0, 1}, rot = {0, 0, 45}}}):tags().faces)
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        [
            "{{1, -0.5}, {1, 0.5}, {-1, 0.5}, {-1, -0.5}} 24 20 {2, 0}",
            "5",
            "{0.2, 0.1, 0.01}",
            "{back=24, front=24, hole=24, side=24} 0",
            "1",
            "{0, -0.05, 4.95} 0.02 {1, 1, 5}",
            "{end=8, inside=40, side=40, start=8} true",
            "{bottom=1, side=256, top=1} 0.15",
            "{end=1, side=24, start=1}",
        ]
    );
    assert_eq!(
        report.warnings,
        ["pipe: only a bend of 0.01 fits at some corners, not 0.05"]
    );
}

#[test]
fn impossible_curves_are_explained() {
    for (source, expected) in [
        (
            r#"shape("a", {{0, 0}, {1, 0, 2}, {1, 1}}, 1)"#,
            "shape: 'outline': entry 2 must be {x, y}, got a list with 3 entries",
        ),
        (
            r#"shape("a", rect(1), {depth = 1, holes = {circle(0.1), circle(2)}})"#,
            "shape: hole 2 is not inside the outline",
        ),
        (
            r#"shape("a", rect(1), {depth = 1, holes = {circle(0.1), 5}})"#,
            "shape: 'holes': entry 2 must be a list of {x, y}, got 5",
        ),
        (
            r#"fillet(rect(1), {0.1, 0.2})"#,
            "fillet: 'r' needs one radius for all or one for each of the 4 points, got 2",
        ),
        (
            r#"pipe("a", {{0, 0, 0}, {1, 0, 0}}, {r = 0.1, wall = 0.1})"#,
            "pipe: 'wall' must be larger than 0 and smaller than 'r'",
        ),
        (
            r#"sweep("a", rect(0.1), {{0, 0, 0}, {1, 0, 0}, {1, 0, 0}}, {bend = 1})"#,
            "sweep: point 3 is in the same place as the one before",
        ),
        (
            r#"sweep("a", rect(0.1), {{0, 0, 0}, {1, 0, 0}}, {bend = 1, smooth = true})"#,
            "sweep: use either 'bend' or 'smooth'",
        ),
        (
            r#"loft("a", {{rect(1)}, {rect(1), pos = {0, 0, 1}}})"#,
            "loft: 'sections': entry 2: unknown option 'pos', did you mean 'at'?",
        ),
        (
            r#"loft("a", {rect(1), rect(2)})"#,
            "loft: 'sections': entry 1 must be {outline, at = {x, y, z}}, got a list with 4 entries",
        ),
        (
            r#"revolve("a", {{0, 0}, {1, 1}})"#,
            "unknown name 'revolve', did you mean 'lathe'?",
        ),
    ] {
        let message = failure(source);
        let message = message.lines().next().unwrap();
        assert_eq!(message, format!("test.luau:1: {expected}"), "{source}");
    }
}

#[test]
fn coarse_meshes_become_round() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        local ball = box("ball", 2):subdivide(3)
        print(ball:stats().faces, ball:stats().closed, ball:bounds().size.x < 2)
        print(box("grid", 1):subdivide({smooth = false}):stats().volume, get("grid"):tags().faces)
        local can = box("can", 2)
        can:faces("top | bottom"):edges():crease()
        print(can:subdivide(2):bounds().size.y)
        -- The width is measured in the scene
        local case = box("case", 1):scale(0.1)
        local new = case:edges({sharp = 30}):support(0.01)
        print(#new, case:stats().volume, case:faces("top"):size())
        case:edges({sharp = 30}):support(1)
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        [
            "384 true true",
            "1 {back=4, bottom=4, front=4, left=4, right=4, side=16, top=4}",
            "2",
            "48 0.001 0.01",
        ]
    );
    assert_eq!(report.warnings.len(), 1);
    assert!(report.warnings[0].starts_with("support: only a width of 0.00"));
    for (source, expected) in [
        (
            r#"box("a", 1):subdivide(9)"#,
            "subdivide: the level must be from 1 to 6",
        ),
        (
            r#"box("a", 1):edges():crease(2)"#,
            "crease: the crease must be from 0 to 1",
        ),
        (
            r#"box("a", 1):faces():crease()"#,
            "crease: this works on edges, not on faces",
        ),
        (
            r#"box("a", 1):subsurf()"#,
            "object has no function 'subsurf', did you mean 'subdivide'?",
        ),
    ] {
        let message = failure(source);
        let message = message.lines().next().unwrap();
        assert_eq!(message, format!("test.luau:1: {expected}"), "{source}");
    }
}

#[test]
fn edges_look_hard_or_smooth() {
    let mut scene = Scene::new();
    try_run(
        &mut scene,
        r#"
        local rod = cylinder("rod", {r = 1, h = 1, seg = 8}):shade(50)
        rod:faces("top"):outline():shade("smooth")
        local gem = sphere("gem", {r = 1}):shade(0)
        gem:faces("top"):shade("auto")
        local bent = {{3, 0, 0}, {4, 0, 0}, {4, 1, 0}}
        pipe("hose", bent, {r = 0.1, seg = 8})
        pipe("bar", bent, {r = 0.1, seg = 6})
        "#,
    )
    .unwrap();
    let hard = |name: &str| {
        let mesh = scene.node(scene.find(name).unwrap()).unwrap().mesh();
        let mesh = mesh.unwrap();
        mesh.edges().filter(|&e| mesh.looks_hard(e)).count()
    };
    assert_eq!(hard("rod"), 8);
    assert!(hard("gem") > 900);
    // Only the rims at both ends, but a pipe with few segments has flat sides
    assert_eq!(hard("hose"), 16);
    assert!(hard("bar") > 12);
    for (source, expected) in [
        (
            r#"box("a", 1):shade(200)"#,
            "shade: the angle must be from 0 to 180",
        ),
        (
            r#"box("a", 1):verts():shade("hard")"#,
            "shade: select edges or faces",
        ),
        (
            r#"box("a", 1):edges():shade("sharp")"#,
            "shade: 'look' must be \"hard\" or \"smooth\" or \"auto\", got \"sharp\"",
        ),
        (
            r#"box("a", 1):shade_smooth()"#,
            "object has no function 'shade_smooth', did you mean 'shade'?",
        ),
    ] {
        let message = failure(source);
        let message = message.lines().next().unwrap();
        assert_eq!(message, format!("test.luau:1: {expected}"), "{source}");
    }
}

#[test]
fn flat_details_lie_on_round_bodies() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        local base = group("base", {at = {0, 3, 0}, rot = {0, 90, 0}})
        local tank = cylinder("tank", {r = 0.5, h = 1, seg = 64, parent = base})
        local vent = box("vent", {0.6, 0.3, 0.06, at = {0, 0, 1}, parent = base})
        vent:faces("front"):vent(5, {border = 0.03, depth = 0.02})
        vent:wrap(tank)
        -- The group has turned the front to +X
        print(vent:stats().closed, vent:bounds().max.x, vent:bounds().size.y, vent:tags().faces.vent > 5)
        local before = tank:stats().volume
        tank:union(vent)
        print(tank:stats().closed, tank:stats().volume > before)

        local ring = box("ring", {1, 0.1, 0.02, at = {2, 3, 0}, rot = {0, 90, 0}})
        ring:position({2, 3.2, 0}):wrap(tank, {offset = 0.01})
        print(ring:bounds().max.x, ring:bounds().min.y)

        plane("sheet", 1)
        box("label", {0.4, 0.2, 0.01, at = {0.4, 1, 0}, rot = {-90, 0, 0}}):wrap(get("sheet"))
        "#,
    )
    .unwrap();
    assert_eq!(report.log, ["true 0.53 0.3 true", "true true", "0.52 3.15"]);
    assert_eq!(
        report.warnings,
        ["wrap: a part of label lies beyond the border of sheet"]
    );
    for (source, expected) in [
        (
            r#"box("a", 1):wrap(get("a"))"#,
            "wrap: an object cannot lie on itself",
        ),
        (
            r#"box("a", 1); box("b", {1, at = {5, 0, 0}}):wrap(get("a"))"#,
            "wrap: the line along its own Z axis misses the surface, place the object in front of \
             it with +Z pointing away",
        ),
        (
            r#"box("a", 1); box("b", 1):shrinkwrap(get("a"))"#,
            "object has no function 'shrinkwrap', did you mean 'wrap'?",
        ),
    ] {
        let message = failure(source);
        assert!(message.contains(expected), "{source}: {message}");
    }
}

#[test]
fn ready_made_parts_fit() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        -- Parts do not use what the script has defined
        function prism() error("not this one") end
        local base = box("base", {1, 0.1, 1, at = {0, 2, 0}})
        for _, head in {"hex", "socket", "round", "flat"} do
          local b = bolt(head, {r = 0.1, h = 0.5, head = head, at = {1, 0.05, 0}, parent = base})
          assert(b:stats().closed and b:parent() == base)
          print(head, b:bounds().min.y, b:bounds().max.y > 2.05, #b:faces("tip"))
        end
        local screw = bolt("screw", {r = 0.1, h = 0.5, thread = true, rot = {0, 0, 90}})
        print(screw:tags().faces.head, screw:stats().closed, screw:bounds().max.x)
        local rod = thread("rod", {r = 1, h = 4, pitch = 0.5, anchor = "bottom"})
        print(rod:bounds().min.y, rod:bounds().max, rod:stats().closed)
        -- Two gears in contact share no space, but they would after half a tooth
        local function overlap(turn)
          local a = gear("a", {teeth = 12, r = 1, h = 1, bore = 0.2})
          local b = gear("b", {teeth = 24, r = 2, h = 1, at = {0, 0, 3}, rot = {0, turn, 0}})
          assert(a:stats().closed and b:stats().closed)
          local is_hit = pcall(function() a:intersect(b) end)
          local volume = if is_hit then a:stats().volume else 0
          a:delete()
          if #find("b") > 0 then b:delete() end
          return volume
        end
        print(overlap(7.5) < 0.0001, overlap(0) > 0.01)
        local pull = handle("pull", {w = 1, h = 0.4, r = 0.05, foot = 0.1})
        print(pull:tags().faces.foot > 0, pull:stats().closed, pull:bounds().size)
        local wire = cable("wire", {{0, 1, 0}, {2, 1, 0}}, {r = 0.01, sag = 0.1})
        print(wire:bounds().min.y, wire:bounds().size.x)
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        [
            "hex 1.55 true 1",
            "socket 1.55 true 1",
            "round 1.55 true 1",
            "flat 1.55 false 1",
            "15 true 0.5",
            "0 {1, 4, 1} true",
            "true true",
            "true true {1.2, 0.45, 0.2}",
            "0.789992 2.00677",
        ]
    );
}

#[test]
fn objects_are_put_into_their_place() {
    let printed = output(
        r#"
        local desk = box("desk", {1.4, 0.75, 0.7, at = {3, 0, 0}, anchor = "bottom"})
        -- From above, wherever it was before, and also if it is a part of the other one
        local lamp = cylinder("lamp", {r = 0.1, h = 0.3, parent = desk})
        print(lamp:place_on(desk, {at = {3.5, 9, 0.1}}):bounds().center, lamp:bounds().min.y)
        print(box("book", {0.2, 0.3, 0.05, at = {3, 0, 0}}):place_on("desk", {side = "back", spin = 90}):bounds().size)
        -- Its front looks down on a wall, and its back can touch it instead
        local knob = cone("knob", {r = 0.1, h = 0.2}):place_on(desk:faces("front"))
        print(knob:faces("bottom"):center(), knob:faces("bottom"):normal(), knob:rotation())
        local sign = group("sign", {box("plate", {0.4, 0.2, 0.02, at = {7, 7, 7}})})
        sign:place_on(desk:faces("right"), {at = {9, 0.5, 0.1}, side = "back", offset = 0.01})
        print(sign:bounds().min, sign:bounds().size)
        local bulb = cone("bulb", {r = 0.1, h = 0.2}):place_on(desk:faces("bottom"), {side = "top"})
        print(bulb:bounds().max.y, bulb:faces("bottom"):normal())
        local screw = bolt("screw", {r = 0.01, h = 0.1}):place_on(desk:faces("left"), {side = "origin"})
        print(screw:position(), screw:bounds().max.x)

        -- Uneven ground
        local slope = plane("slope", {10, 10, at = {0, -5, 0}}):rotate({0, 0, 45})
        local hut = box("hut", 1):place_on(slope)
        print(hut:bounds().min.y, hut:place_on(slope, {sink = true}):bounds().min.y)
        "#,
    );
    assert_eq!(
        printed,
        [
            "{3.5, 0.9, 0.1} 0.75",
            "{0.3, 0.05, 0.2}",
            "{3, 0.375, 0.35} {0, 0, -1} {90, 0, 0}",
            "{3.71, 0.4, -0.1} {0.02, 0.2, 0.4}",
            "0 {0, -1, 0}",
            "{2.3, 0.375, 0} 2.4",
            "-4.5 -5.5",
        ]
    );
    let printed = output(
        r#"
        local base = box("base", {2, 1, 1, at = {1, 2, 3}})
        local lid = box("lid", {1, 0.2, 0.5}):align(base, {x = "max", y = "after", z = "center", gap = 0.1})
        print(lid:bounds().min, lid:bounds().max)
        print(lid:align(base:faces("left"), {x = "before"}):bounds().max, lid:align("base", {y = "min"}):bounds().min)

        local part = box("part", 1):move({1.9, 0.2, 0.3}):rotate({0, 85, 0}):snap({0.5, 0, 0.25}, {turn = 90})
        print(part:position(), part:rotation())

        local a, b, c = box("a", 1), box("b", {2, 1, 1}), box("c", 1)
        print(distribute({a, b, c}, "x", {from = -3, to = 3}), b:position().x, c:position().x)
        print(distribute({a, b, c}, "x", {gap = 0.5, to = 0}), a:position().x, c:position().x)

        -- Parts of a parent that is turned and scaled
        local trunk = group("trunk", {}, {at = {5, 0, 0}, rot = {0, 90, 0}}):scale(2)
        local stem = box("stem", {1, 1, 1, parent = trunk})
        local arm = box("arm", {0.5, 2, 0.5, rot = {20, 30, 40}}):attach("bottom", stem:faces("front"), {offset = 0.1})
        print(arm:faces("bottom"):center(), arm:faces("bottom"):normal(), arm:parent():name())
        local twin = box("twin", 1):attach("right", arm:faces("top"), {follow = false, spin = 90})
        print(twin:faces("left"):center(), twin:parent())
        "#,
    );
    assert_eq!(
        printed,
        [
            "{1, 2.6, 2.75} {2, 2.8, 3.25}",
            "{0, 2.8, 3.25} {-1, 1.5, 2.75}",
            "{2, 0.2, 0.25} {0, 90, 0}",
            "1 0 2.5",
            "0.5 -4.5 -0.5",
            "{6.1, 0, 0} {-1, 0, 0} stem",
            "{9.1, 0, 0} nil",
        ]
    );
}

#[test]
fn modules_are_laid_out_by_a_plan() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        local wall = box("wall", {2, 3, 0.2, at = {50, 1.5, 7}})
        local pillar = box("pillar", {0.2, 3, 0.2, anchor = "bottom"})
        local lamp = sphere("lamp", {r = 0.1})
        local room = layout("room", [[
            o-o
            | .
            o-o
        ]], {["-"] = wall, ["|"] = {wall, 90}, o = pillar, x = lamp}, {cell = 1.1, at = {10, 0, 0}})
        print(room:bounds().min, room:bounds().max, #room:children())
        print(get("wall2"):position(), get("wall2"):rotation(), get("wall"):parent())
        local wide = layout("wide", {"LL"}, {L = lamp}, {cell = {3, 1}, keep = true})
        print(wide:bounds().size.x, lamp:position(), lamp:parent())
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        [
            "{8.8, 0, -1.2} {11.2, 3, 1.2} 7",
            "{-1.1, 1.5, 0} {0, 90, 0} room (group)",
            "3.2 {0, 0, 0} nil",
        ]
    );
    assert_eq!(report.warnings, ["layout: 'lamp' (x) is not in the plan"]);
}

#[test]
fn impossible_places_are_explained() {
    for (source, expected) in [
        (
            r#"box("a", 1):place_on(box("b", {1, 1, 1, at = {5, 0, 0}}))"#,
            "place_on: 'a' is not above 'b' (x 4.5 to 5.5, z -0.5 to 0.5), but at x -0.5 to 0.5, \
             z -0.5 to 0.5. Say where with 'at'",
        ),
        (
            r#"local a = box("a", 1) a:place_on(a:faces("top"))"#,
            "place_on: an object cannot be placed on itself",
        ),
        (
            r#"local a = box("a", 1) a:place_on(a)"#,
            "place_on: 'a' has no mesh besides the object itself",
        ),
        (
            r#"box("a", 1):place_on(box("b", 1):edges())"#,
            "place_on: faces are needed, not edges",
        ),
        (
            r#"box("a", 1):place_on("c")"#,
            "place_on: 'target': there is no object named 'c'",
        ),
        (
            r#"box("a", 1):attach("tip", box("b", 1):faces("top"))"#,
            "attach: no face of 'a' has the tag 'tip', did you mean 'top'?",
        ),
        (
            r#"box("a", 1):attach("top", box("b", 1))"#,
            "attach: 'to' must be faces, as in object:faces(\"top\")",
        ),
        (
            r#"box("a", 1):align(box("b", 1))"#,
            "align: give at least one of 'x', 'y' and 'z'",
        ),
        (
            r#"distribute({box("a", 1)}, "x")"#,
            "distribute: 'objects' needs at least two objects",
        ),
        (
            r#"layout("a", {"W?"}, {W = box("b", 1)}, {cell = 1})"#,
            "layout: row 1 has the letter '?' without a module, there is: W",
        ),
        (
            r#"layout("a", {"W"}, {Wall = box("b", 1)}, {cell = 1})"#,
            "layout: 'modules': 'Wall' is not a single letter",
        ),
        (
            r#"layout("a", {"W"}, {W = 3}, {cell = 1})"#,
            "layout: 'modules': 'W' must be an object or {object, degrees}, got 3",
        ),
    ] {
        let message = failure(source);
        let message = message.lines().next().unwrap();
        assert_eq!(message, format!("test.luau:1: {expected}"), "{source}");
    }
    let report = try_run(
        &mut Scene::new(),
        r#"distribute({box("a", 1), box("b", 1)}, "x", {from = 0, to = 1.5})"#,
    );
    assert_eq!(
        report.unwrap().warnings,
        ["distribute: the objects overlap by 0.5, there is too little space"]
    );
}

#[test]
fn walls_get_doors_and_windows() {
    let printed = output(
        r#"
        -- The outside does not depend on the direction of the line
        local plan = {{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}
        local back = {{-4, 3}, {4, 3}, {4, -3}, {-4, -3}}
        for i, points in {plan, back} do
            local w = wall("w" .. i, points, {closed = true})
            print(w:bounds().size, w:faces("outside"):bounds().size, w:faces("inside"):bounds().size, w:stats().volume)
        end
        local open = wall("open", {{0, 0}, {5, 0}, {5, -4}}, {depth = 0.2, line = "outside", h = 3})
        print(open:bounds().min, open:bounds().max, open:faces("end"):count(), open:stats().closed)
        print(open:faces("outside", {normal = {0, 0, 1}}):center(), open:faces("outside", {normal = {1, 0, 0}}):center())

        -- The place only has to be near the wall
        local faces, place = open:opening({1, 2}, {at = {2, 0, -1}})
        print(place.at, place.rot, place.depth, faces:count(), open:stats().closed, open:bounds().size.y)
        local hole, side = open:opening(0.8, {at = {4, 1, -2}, form = "circle"})
        print(side.at, side.rot, hole:bounds().size)
        -- A wall without tags has its outside at the closest side, and in the middle at the front
        for i, z in {10, 9.9} do
            local plain = box("plain" .. i, {4, 3, 0.3, at = {0, 1.5, 10}})
            local _, found = plain:opening({0.5, 1}, {at = {z - 10, 1, z}})
            print(found.at, found.rot.y)
        end
        "#,
    );
    assert_eq!(
        printed,
        [
            "{8.24, 2.7, 6.24} {8.24, 2.7, 6.24} {7.76, 2.7, 5.76} 18.144",
            "{8.24, 2.7, 6.24} {8.24, 2.7, 6.24} {7.76, 2.7, 5.76} 18.144",
            "{0, 0, -4} {5, 3, 0} 2 true",
            "{2.5, 1.5, 0} {5, 1.5, -2}",
            "{2, 0, 0} {0, 0, 0} 0.2 3 true 3",
            "{5, 1, -2} {0, 90, 0} {0.2, 0.8, 0.8}",
            "{0, 1, 10.15} 0",
            "{-0.1, 1, 9.85} 180",
        ]
    );
    let printed = output(
        r#"
        local w = wall("w", {{-4, 0}, {4, 0}})
        local a = window("a", {1, 1.2}, {wall = w, at = {-3, 0.9, 1}, panes = {2, 3}, trim = 0.1})
        print(a:position(), a:parent(), a:bounds().min, a:bounds().max)
        print(a:faces("glass"):bounds().size, a:faces("frame"):bounds().size, a:stats().closed)
        local b = window("b", {1, 1.5}, {wall = w, at = {-1, 0.5, 0}, form = "pointed", sill = 0, glass = false, inset = 0.02})
        print(b:bounds().min, b:bounds().max, b:tags().faces.glass)

        local c = door("c", {1, 2.1}, {wall = w, at = {1, 0, 0}, open = 90})
        local leaf = c:children()[1]
        print(c:bounds().size.y, leaf, leaf:position(), leaf:faces("leaf"):bounds().min, leaf:faces("leaf"):bounds().max)
        leaf:rotation({0, 0, 0})
        print(leaf:faces("leaf"):bounds().min, leaf:faces("leaf"):bounds().max)
        local d = door("d", {1.6, 2.2}, {wall = w, at = {3, 0, 0}, form = "arch", style = "planks", leaves = 2, handle = "none"})
        for _, leaf in d:children() do print(leaf:name(), leaf:bounds().min, leaf:bounds().max) end

        -- Without a wall they stand on their own
        local free = window("free", 1, {at = {0, 1, 5}, rot = {0, 90, 0}, sill = 0})
        print(free:bounds().min, free:bounds().max)
        "#,
    );
    assert_eq!(
        printed,
        [
            "{-3, 0.9, 0.12} w (16v 12f) {-3.61, 0.8, -0.14} {-2.39, 2.2, 0.17}",
            "{0.94, 1.14, 0.01} {1, 1.2, 0.07} true",
            "{-1.5, 0.5, 0.03} {-0.5, 2, 0.1} nil",
            "2.1 c_leaf (400v 312f) {-0.447, 0, -0.24} {0.553, 0.006, -1.014} {0.593, 2.047, -0.12}",
            "{0.553, 0.006, -0.12} {1.447, 2.047, -0.08}",
            "d_leaf1 {2.253, 0.006, -0.145} {2.9985, 2.14685, -0.08}",
            "d_leaf2 {3.0015, 0.006, -0.145} {3.747, 2.14685, -0.08}",
            "{-0.07, 1, 4.5} {0, 2, 5.5}",
        ]
    );
}

#[test]
fn floors_and_stairs_connect_levels() {
    let printed = output(
        r#"
        local plan = {{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}
        local upper = floor("upper", plan, {h = 0.3, at = {0, 3, 0}, holes = {{1, -2}, {3, -2}, {3, 1}, {1, 1}}})
        print(upper:bounds().min, upper:bounds().max, upper:faces("top"):normal(), upper:stats().volume)
        print(upper:faces("hole"):bounds().min, upper:faces("hole"):bounds().max)

        for _, kind in {"solid", "slab", "open"} do
            local s = stairs(kind, {h = 3, steps = 15, kind = kind, going = 0.3})
            print(kind, s:faces("tread"):bounds().min, s:faces("tread"):bounds().max, s:stats().closed)
        end
        local left = stairs("left", {h = 3, steps = 15, turn = 90, going = 0.3, at = {0, 1, 0}})
        print(left:bounds().min, left:bounds().max, left:faces("landing"):center())
        local right = stairs("right", {h = 3, steps = 15, turn = -180, going = 0.3, railing = "both"})
        print(right:bounds().min, right:bounds().max, right:position())
        local spiral = spiral_stairs("spiral", {h = 3, steps = 16, turn = 270, railing = false})
        print(spiral:faces("tread"):bounds().max.y, spiral:faces("tread", {near = {0, 0.2, 1}}):center())

        local rail = railing("rail", {{0, 0, 0}, {3, 1, 0}, {3, 1, 3}}, {h = 1, every = 1.5, at = {0, 2, 0}})
        print(rail:bounds().min, rail:bounds().max, rail:position())
        print(railing("flat", {{0, 0}, {3, 0}, {3, 3}}, {h = 1}):bounds().max)
        "#,
    );
    assert_eq!(
        printed,
        [
            "{-4, 2.7, -3} {4, 3, 3} {0, 1, 0} 12.6",
            "{1, 2.7, -2} {3, 3, 1}",
            "solid {-0.5, 0.2, -4.2} {0.5, 2.8, 0} true",
            "slab {-0.5, 0.2, -4.2} {0.5, 2.8, 0} true",
            "open {-0.46, 0.2, -4.2} {0.46, 2.8, 0.02} true",
            "{-2.6, 1, -2.8} {0.5, 3.8, 0} {0, 2.4, -2.3}",
            "{-0.5, 0, -2.8} {1.6, 3.70496, 0.3} {0, 0, 0}",
            "2.8125 {0.107138, 0.1875, 0.586633}",
            "{-0.02, 2, -0.0337882} {3.03168, 4.00262, 3.02} {0, 2, 0}",
            "{3.03, 1, 3.02}",
        ]
    );
}

#[test]
fn roofs_fit_on_their_walls() {
    let printed = output(
        r#"
        for _, kind in {"gable", "hip", "shed", "gambrel", "mansard"} do
            local roof = roof(kind, {8, 6}, {kind = kind, pitch = 45, at = {0, 3, 0}, overhang = 0.5, verge = 0.25})
            local low = roof:faces("soffit"):bounds()
            print(kind, low.min, low.max, roof:stats().closed, #roof:children())
            for _, wall in roof:children() do
                print(wall:name(), wall:bounds().min, wall:bounds().max, wall:faces("outside"):normal(), wall:stats().closed)
            end
        end
        -- The ridge follows the longer side, and rows of tiles do not change the size
        local long = roof("long", {4, 9}, {courses = 0.3})
        local smooth = roof("smooth", {4, 9})
        print(long:children()[1]:faces("outside"):normal(), smooth:bounds().size, long:faces("roof"):count() > 20, long:stats().closed)
        print(roof("across", {4, 9}, {ridge = "x"}):children()[1]:faces("outside"):normal())
        print(#roof("open", 5, {gable = 0}):children(), roof("tent", 5, {kind = "hip", courses = 0.4}):stats().closed)
        local attic = window("attic", 0.8, {wall = "long_gable1", at = {0, 0.5, 4.5}, form = "circle"})
        print(attic:position(), attic:parent():name())
        "#,
    );
    assert_eq!(
        printed,
        [
            "gable {-4.25, 2.5, -3.5} {4.25, 6, 3.5} true 2",
            "gable_gable1 {3.76, 3, -3} {4, 6, 3} {1, 0, 0} true",
            "gable_gable2 {-4, 3, -3} {-3.76, 6, 3} {-1, 0, 0} true",
            "hip {-4.5, 2.5, -3.5} {4.5, 6, 3.5} true 0",
            "shed {-4.25, 2.5, -3.5} {4.25, 9.5, 3.5} true 3",
            "shed_gable1 {3.76, 3, -2.76} {4, 8.76, 3} {1, 0, 0} true",
            "shed_gable2 {-4, 3, -2.76} {-3.76, 8.76, 3} {-1, 0, 0} true",
            "shed_gable3 {-4, 3, -3} {4, 9, -2.76} {0, 0, -1} true",
            "gambrel {-4.25, 1.92775, -3.5} {4.25, 7.03006, 3.5} true 2",
            "gambrel_gable1 {3.76, 3, -3} {4, 7.03006, 3} {1, 0, 0} true",
            "gambrel_gable2 {-4, 3, -3} {-3.76, 7.03006, 3} {-1, 0, 0} true",
            "mansard {-4.5, 1.92775, -3.5} {4.5, 6.51503, 3.5} true 0",
            "{0, 0, 1} {4.8, 1.92465, 9.4} true true",
            "{1, 0, 0}",
            "0 true",
            "{0, 0.5, 4.5} long_gable1",
        ]
    );
}

#[test]
fn ornaments_have_exact_sizes() {
    let printed = output(
        r#"
        local function show(object)
            print(object:bounds().min, object:bounds().max, object:stats().closed, #find())
        end
        show(arch("smooth", {2, 3}, {ring = 0.25, depth = 0.5}))
        show(arch("stones", {2, 3}, {ring = 0.25, depth = 0.5, stones = 9, at = {5, 0, 0}}))
        show(arch("pointed", {2, 3}, {form = "pointed", stones = 8, rot = {0, 90, 0}}))
        show(column("round", {h = 3, r = 0.2}))
        show(column("fluted", {h = 3, r = 0.2, flutes = 20, base = false, capital = false, at = {2, 1, 0}}))
        show(column("square", {h = 3, r = 0.2, square = true}))
        print(get("round"):faces("shaft"):bounds().size, get("stones"):faces("key"):bounds().max.y)

        -- The direction of the plan makes no difference, and the inside is smaller
        local plan = {{-2, -1}, {2, -1}, {2, 1}, {-2, 1}}
        local back = {{-2, 1}, {2, 1}, {2, -1}, {-2, -1}}
        for i, points in {plan, back} do
            show(moulding("out" .. i, points, {closed = true, w = 0.1, h = 0.2, offset = 0.12, at = {0, 2, 0}}))
            show(moulding("in" .. i, points, {closed = true, side = "inside", w = 0.1, offset = 0.12, profile = "skirting"}))
        end
        local open = moulding("open", {{0, 0}, {3, 0}}, {profile = "round"})
        show(open)
        print(open:faces("end"):count(), wall("side", {{0, 0}, {3, 0}}):faces("outside"):normal())
        "#,
    );
    assert_eq!(
        printed,
        [
            "{-1.25, 0, -0.25} {1.25, 3.25, 0.25} true 1",
            "{3.75, 0, -0.26875} {6.25, 3.2875, 0.26875} true 2",
            "{-0.2, 0, -1.3} {0.2, 3.31624, 1.3} true 3",
            "{-0.28, 0, -0.28} {0.28, 3, 0.28} true 4",
            "{1.8, 1, -0.2} {2.2, 4, 0.2} true 5",
            "{-0.28, 0, -0.28} {0.28, 3, 0.28} true 6",
            "{0.4, 2.667, 0.4} 3.2875",
            "{-2.22, 2, -1.22} {2.22, 2.2, 1.22} true 7",
            "{-1.88, 0, -0.88} {1.88, 0.1, 0.88} true 8",
            "{-2.22, 2, -1.22} {2.22, 2.2, 1.22} true 9",
            "{-1.88, 0, -0.88} {1.88, 0.1, 0.88} true 10",
            "{0, 0, 0} {3, 0.1, 0.08} true 11",
            "2 {0, 0, 1}",
        ]
    );
}

#[test]
fn terrain_is_repeatable_and_can_be_level() {
    let printed = output(
        r#"
        local function heights(object)
            local result = {}
            for _, x in {-15, -5, 5, 15} do
                table.insert(result, object:raycast({x, 50, 3}, {0, -1, 0}).point.y)
            end
            return result
        end
        local land = terrain("land", {40, 30}, {h = 5, seed = 3, base = 2})
        local top = land:faces("top")
        print(#top, top:bounds().size, land:bounds().size.y, land:stats().closed)
        local middle = land:raycast({0, 50, 0}, {0, -1, 0}).point
        print(math.abs(middle.y) < 1e-5)
        local same, other = heights(terrain("same", {40, 30}, {h = 5, seed = 3})), heights(terrain("other", {40, 30}, {h = 5, seed = 4}))
        for i, y in heights(land) do print(y == same[i], y == other[i]) end

        -- Everything below the house is level, and the ground farther away stays as it was
        local before = heights(land)
        local site = land:level({{-4, -3}, {4, -3}, {4, 3}, {-4, 3}}, {y = 1.5, blend = 3})
        print(site:bounds().min.y, site:bounds().max.y, #site, site:normal())
        local house = box("house", {8, 2, 6}):place_on(land)
        print(house:bounds().min)
        local after = heights(land)
        print(before[1] == after[1], before[2] == after[2], before[4] == after[4], land:stats().closed)

        -- A road is as high as the ground at its points
        local slope = terrain("slope", 20, {form = function(x, z) return 0.1 * z + 0.3 * math.sin(3 * x) end, base = 0})
        print(slope:bounds().size.y, slope:stats().closed)
        local road = slope:level({{0, -8}, {0, 8}}, {w = 2, blend = 1})
        local hit = slope:raycast({0.9, 50, 4}, {0, -1, 0})
        print(road:bounds().min, road:bounds().max, hit.point, #road)
        terrain("flat", 10, {h = 0})
        terrain("alps", 10, {kind = "mountains", h = 3, seg = 20})
        print(get("flat"):faces("top"):bounds().size, get("alps"):faces("top"):bounds().size)
        "#,
    );
    assert_eq!(
        printed,
        [
            "3072 {40, 5, 30} 7 true",
            "true",
            "true false",
            "true false",
            "true false",
            "true false",
            "1.5 1.5 120 {0, 1, 0}",
            "{-4, 1.5, -3}",
            "true false true true",
            "2.59981 false",
            "{-0.9375, -0.8, -9.0625} {0.9375, 0.8, 9.0625} {0.9, 0.4, 4} 340",
            "{10, 0, 10} {10, 3, 10}",
        ]
    );
}

#[test]
fn things_are_spread_without_overlaps() {
    let source = r#"
        local land = terrain("land", 30, {h = 3})
        local house = box("house", {6, 3, 5}):place_on(land)
        local road = land:level({{-10, 10}, {10, 10}}, {w = 2})
        local tree = cylinder("tree1", {r = 0.2, h = 1, anchor = "bottom"})
        sphere("crown", {r = 1, at = {0, 1.5, 0}, parent = tree})
        local forest = scatter("forest", tree, land, {count = 40, scale = {0.5, 1}, avoid = {house, road}, linked = true})
        local trees = forest:children()
        print(#trees, trees[1]:name(), trees[40]:name())
        local overlaps, blocked, floating, smallest, largest = 0, 0, 0, 9, 0
        for i, a in trees do
            local p, size = a:position(), a:bounds().size.y / 2.5
            smallest, largest = math.min(smallest, size), math.max(largest, size)
            for k = i + 1, #trees do
                local q = trees[k]:position()
                local apart = math.sqrt((p.x - q.x) ^ 2 + (p.z - q.z) ^ 2)
                if apart < size + trees[k]:bounds().size.y / 2.5 - 1e-4 then overlaps += 1 end
            end
            if math.max(math.abs(p.x) - 3, 0) ^ 2 + math.max(math.abs(p.z) - 2.5, 0) ^ 2 < (size - 1e-4) ^ 2 then blocked += 1 end
            -- The edge of the road follows the faces
            if math.abs(p.z - 10) < 0.75 + size and math.abs(p.x) < 10 then blocked += 1 end
            local hit = land:raycast(p + vec(0, 50, 0), {0, -1, 0})
            if p.y > hit.point.y + 1e-4 or p.y < hit.point.y - 0.3 then floating += 1 end
        end
        print(overlaps, blocked, floating, smallest >= 0.5, largest <= 1, largest - smallest > 0.3)
        print(trees[7]:position(), trees[7]:rotation())
        "#;
    let printed = output(source);
    assert_eq!(printed, output(source));
    assert_eq!(printed[..2], ["40 tree1 tree40", "0 0 0 true true true"]);

    let printed = output(
        r#"
        -- Only on the faces that are not too steep, and with the slope if it is wanted
        local ramp = terrain("ramp", 10, {form = function(x, z) return if x > 0 then x else 0 end, seg = 10})
        local stone = box("stone", {0.4, 0.2, 0.3, at = {0, 9, 0}})
        local flat = scatter("flat", stone, ramp, {distance = 1, slope = 30, keep = true})
        local steep = scatter("steep", stone, ramp:faces({x = {0, 5}}), {count = 10, tilt = 1, turn = 0, slope = 50, keep = true})
        print(flat:bounds().max.x <= 0.3, #flat:children() > 20, flat:bounds().max.y, get("stone"):position().y)
        print(steep:bounds().min.x > -0.3, #steep:children(), steep:children()[2]:rotation())
        -- The same thing twice comes more often
        local mixed = scatter("mixed", {stone, stone, box("other", 0.1)}, ramp, {count = 60, distance = 0.2, slope = 1, keep = true})
        local others = 0
        for _, child in mixed:children() do
            if child:name():find("other") then others += 1 end
        end
        print(others > 8, others < 32)
        "#,
    );
    assert_eq!(
        printed,
        ["true true 0.2 9", "true 10 {0, 0, 45}", "true true"]
    );
    let source = "box('a', 1) plane('p', 4) scatter('s', 'a', 'p', {count = 50})";
    let report = try_run(&mut Scene::new(), source).unwrap();
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(report.warnings[0].starts_with("scatter: only "));
    assert!(report.warnings[0].ends_with(" of 50 found a place"));
}

#[test]
fn rocks_have_the_wanted_size() {
    let printed = output(
        r#"
        for seed = 1, 5 do
            local a = rock("a" .. seed, {1.6, 1.1, 1.3}, {seed = seed, detail = seed, rough = seed / 5})
            print(a:bounds().min, a:bounds().max, a:stats().faces, a:stats().closed, a:stats().volume > 0.7, #a:faces("bottom") > 0)
        end
        "#,
    );
    let faces = [80, 320, 1280, 5120, 20480];
    let expected =
        faces.map(|faces| format!("{{-0.8, 0, -0.65}} {{0.8, 1.1, 0.65}} {faces} true true true"));
    assert_eq!(printed, expected);
}

#[test]
fn impossible_landscapes_are_explained() {
    for (source, expected) in [
        (
            r#"terrain("t", 10, {seg = 1000})"#,
            "terrain: 'seg' must be from 1 to 512",
        ),
        (
            r#"terrain("t", 10, {form = function(x, z) return "a" end})"#,
            "terrain: 'form' must return a number, got a for -5, -5",
        ),
        (
            r#"terrain("t", 10):level({{0, 0}, {1, 0}})"#,
            "level: an area needs at least three points, a line needs its width 'w'",
        ),
        (
            r#"terrain("t", 10):level({{0, 0}, {20, 0}}, {w = 1})"#,
            "level: point 2 is not above or below 't'",
        ),
        (
            r#"terrain("t", 10):level({{20, 0}, {21, 0}, {21, 1}})"#,
            "level: no face of 't' has its centre there: either the place is beside it, or its faces are too large",
        ),
        (
            r#"scatter("s", box("a", 1), terrain("t", 10))"#,
            "scatter: give 'count', 'distance' or both",
        ),
        (
            r#"local t = terrain("t", 10) scatter("s", t, t, {count = 2})"#,
            "scatter: 't' is a part of the ground itself",
        ),
        (
            r#"scatter("s", box("a", 1), box("b", 5):faces("front"), {count = 2})"#,
            "scatter: no part of the ground looks up and is less steep than 40 degrees",
        ),
        (
            r#"scatter("s", box("a", 5), plane("b", 1), {count = 2})"#,
            "scatter: there is no free place on the ground",
        ),
        (
            r#"scatter("s", box("a", 5), plane("b", 1), {count = 2, scale = 2})"#,
            "scatter: 'scale' must be {from, to}, got 2",
        ),
        (
            r#"rock("r", 1, {detail = 9})"#,
            "rock: 'detail' must be from 1 to 5",
        ),
    ] {
        let message = failure(source);
        let message = message.lines().next().unwrap();
        assert_eq!(message, format!("test.luau:1: {expected}"), "{source}");
    }
}

#[test]
fn impossible_buildings_are_explained() {
    for (source, expected) in [
        (
            r#"wall("w", {{0, 0}, {1, 0}, {0, 0.01}})"#,
            "wall: the wall turns back on itself at point 2",
        ),
        (
            r#"wall("w", {{0, 0}, {1, 0}, {1, 0}, {2, 0}})"#,
            "wall: points 2 and 3 are the same",
        ),
        (
            r#"wall("w", {{0, 0, 0}, {1, 1, 0}})"#,
            "wall: all points must have the same height",
        ),
        (
            r#"wall("w", {{0, 0}, {1}})"#,
            "wall: 'points': entry 2 must be {x, z}, got a list with 1 entries",
        ),
        (
            r#"wall("w", {{0, 0}, {5, 0}}):opening(1, {at = {4.8, 1, 0}})"#,
            "opening: the opening reaches beyond the wall or into another opening at {5.298, 1.002, 0.12}",
        ),
        (
            r#"local w = wall("w", {{0, 0}, {5, 0}}) for i = 1, 2 do window("a" .. i, 1, {wall = w, at = {2, 1, 0}}) end"#,
            "window: opening: the opening reaches beyond the wall or into another opening at {2.498, 1.002, 0.12}",
        ),
        (
            r#"window("a", {1, 1}, {frame = 0.6})"#,
            "window: 'frame' is too wide for this size",
        ),
        (
            r#"door("a", {1, 2}, {leaves = 3})"#,
            "door: 'leaves' must be 1 or 2",
        ),
        (
            r#"archway({2, 2}, {rise = 1.5})"#,
            "archway: 'rise' must be larger than 0 and at most half the width, higher arches are pointed",
        ),
        (
            r#"stairs("s", {h = 3, turn = 45})"#,
            "stairs: 'turn' must be 0, 90, 180, -90 or -180",
        ),
        (
            r#"railing("r", {{0, 0, 0}, {0, 2, 0}})"#,
            "railing: points 1 and 2 are too close together",
        ),
        (
            r#"roof("r", {4, 3}, {kind = "gambrel", pitch = 70})"#,
            "roof: 'steep' must be larger than 'pitch' and at most 89",
        ),
        (
            r#"roof("r", {4, 0.4})"#,
            "roof: 'gable' is too thick for this size",
        ),
        (
            r#"arch("a", {2, 1}, {ring = 0})"#,
            "arch: the size, 'ring' and 'depth' must be larger than zero",
        ),
        (
            r#"column("c", {h = 1, r = 0.5})"#,
            "column: 'r' is too large for this height",
        ),
        (
            r#"column("c", {h = 3, r = 0.2, flutes = 3})"#,
            "column: 'flutes' must be 0 or from 6 to 64",
        ),
        (
            r#"box("a", 1):join("a")"#,
            "join: an object cannot be joined with itself",
        ),
    ] {
        let message = failure(source);
        let message = message.lines().next().unwrap();
        assert_eq!(message, format!("test.luau:1: {expected}"), "{source}");
    }
}

#[test]
fn surfaces_get_slots_and_grooves() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        local case = box("case", {2, 1, 1, at = {0, 5, 0}})
        local slots = case:faces("front"):vent(4, {border = 0.1, depth = 0.1, bar = 1})
        -- 7 strips of the same height, 4 of them are slots
        print(#slots, slots:size(), slots:center().z, case:stats().volume)
        local slanted = case:faces("right"):vent(2, {border = 0.1, depth = 0.1, slanted = true})
        print(#slanted, slanted:normal().y > 0.05, case:tags().faces.vent)
        print(#case:faces("top"):vent(3, {border = 0.1, depth = 0.1, upright = true}))

        local hull = box("hull", 1)
        box("part", {1, 1, 1, at = {3, 0, 0}, parent = hull})
        local floor = hull:cut({0, 0, 0}, {1, 0, 0}):groove(0.1, 0.05)
        -- Open at the ends and around the corners
        print(hull:stats().closed, hull:stats().volume, #hull:children())
        hull:faces("front"):cut({0, 0.2, 0}, {0, 1, 0}):groove(0.1, 0.05)
        print(hull:stats().closed, hull:stats().volume, hull:faces("groove"):bounds().size)
        print(#find("*~*"))
        "#,
    )
    .unwrap();
    assert_eq!(
        report.log,
        [
            "4 0.822859 0.4 1.91771",
            "2 true 6",
            "3",
            "true 0.981 1",
            "true 0.9765 {1, 1, 1}",
            "0",
        ]
    );
}

#[test]
fn impossible_parts_are_explained() {
    for (source, expected) in [
        (
            r#"bolt("a", {r = -1})"#,
            "bolt: 'r' must be larger than zero",
        ),
        (
            r#"gear("a", {teeth = 20, r = 1, h = 1, bore = 0.9})"#,
            "gear: 'bore' must be smaller than 0.875 here",
        ),
        (
            r#"thread("a", {r = 1, h = 1, pitch = 2})"#,
            "thread: 'pitch' is too large for this radius",
        ),
        (
            r#"handle("a", {w = 1, h = 1})"#,
            "handle: option 'r' is missing (number): radius of the bar",
        ),
        (
            r#"box("a", 1):faces("front"):vent(3, {border = 0.6, depth = 0.1})"#,
            "vent: inset: the width must be smaller than 0.5 here",
        ),
        (
            r#"plane("a", 1):edges():groove(0.1, 0.1)"#,
            "groove: only closed objects can have grooves, use solidify or fill first",
        ),
        (
            r#"box("a", 1); cable("a", {{0, 0, 0}, {1, 0, 0}}, {r = 0.1})"#,
            "cable: pipe: there is already an object named 'a'",
        ),
        (
            r#"screw("a", {r = 1})"#,
            "unknown name 'screw', did you mean 'bolt'?",
        ),
    ] {
        let message = failure(source);
        let message = message.lines().next().unwrap();
        assert_eq!(message, format!("test.luau:1: {expected}"), "{source}");
    }
    // Nothing remains of a part that could not be finished
    let mut scene = Scene::new();
    let source =
        r#"print(pcall(function() bolt("a", {r = 1, h = 9, thread = true, pitch = 5}) end))"#;
    let report = try_run(&mut scene, source).unwrap();
    assert!(report.log[0].contains("'pitch' is too large"), "{report:?}");
    assert!(report.changes.is_empty(), "{report:?}");
    let short = Settings {
        time_limit: Duration::from_millis(200),
        ..Settings::default()
    };
    let source = "for i = 1, 1e9 do thread('a' .. i, {r = 1, h = 100}) end";
    let error = run(&mut Scene::new(), "test.luau", source, &short).unwrap_err();
    assert!(error.message.contains("stopped after 0.2 s"), "{error}");

    let source = docs::lookup("gear.luau").unwrap();
    assert!(source.contains("involute"));
}

#[test]
fn impossible_copies_are_explained() {
    for (source, expected) in [
        (
            r#"box("a", 1):array(0, {1, 0, 0})"#,
            "array: the number of objects must be from 1 to 1000, got 0",
        ),
        (
            r#"box("a", 1):array(2, {0, 0, 0})"#,
            "array: 'step' must not be zero",
        ),
        (
            r#"box("a", 1):array_around(5, {angle = 0})"#,
            "array_around: 'angle' must not be zero",
        ),
        (
            r#"box("a", 1):array_along({{0, 0, 0}, {1, 0, 0}})"#,
            "array_along: give either 'count' or 'distance'",
        ),
        (
            r#"box("a", 1):array_along({{0, 0, 0}, {1, 0, 0}}, {distance = 0.0001})"#,
            "array_along: the number of objects must be from 1 to 1000, got 10001",
        ),
        (
            r#"box("a", 1):array_along({{0, 0, 0}}, {count = 2})"#,
            "array_along: the path needs at least 2 points",
        ),
        (
            r#"group("a"):mirror("x")"#,
            "mirror: 'a' is a group without a mesh",
        ),
        (
            r#"box("a", 1):array(2, {1, 0, 0}, {join = true, linked = true})"#,
            "array: use either 'join' or 'linked'",
        ),
        (
            r#"box("a", 1):mirror("x", {linked = true})"#,
            "mirror: 'linked' needs a 'name' for the other object",
        ),
        (
            r#"box("a", 1):mirror("x", {name = "a"})"#,
            "mirror: there is already an object named 'a'",
        ),
        (
            r#"local a = box("a", 1) a:faces("top"):delete() a:solidify(0.6)"#,
            "solidify: the thickness must be smaller than 0.5 here, because narrow faces such as \
             bevels would turn inside out",
        ),
        (
            r#"box("a", 1):radial_array(3)"#,
            "object has no function 'radial_array', did you mean 'array_around'?",
        ),
    ] {
        let message = failure(source);
        let message = message.lines().next().unwrap();
        assert_eq!(message, format!("test.luau:1: {expected}"), "{source}");
    }
}

#[test]
fn impossible_booleans_are_explained() {
    for (source, expected) in [
        (
            r#"box("a", 1):subtract(plane("b", 1))"#,
            "'b' is not closed, close it with object:edges({border = true}):fill() first",
        ),
        (
            r#"box("a", 1):flip():union(box("b", 1))"#,
            "'a' is inside out, turn it with object:flip() first",
        ),
        (
            r#"local a = box("a", 1) a:union(a)"#,
            "an object cannot be combined with itself",
        ),
        (
            r#"box("a", 1):union(find("drill*"))"#,
            "'others' contains no objects",
        ),
        (
            r#"box("a", 1):intersect(box("b", {1, 1, 1, at = {3, 0, 0}}))"#,
            "nothing would remain, the objects have nothing in common",
        ),
        (
            r#"box("a", 1):subtract(group("b", {}))"#,
            "'b' is a group without a mesh",
        ),
        (r#"box("a", 1):difference("b")"#, "did you mean 'subtract'?"),
    ] {
        let message = failure(source);
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn faults_are_found_and_repaired() {
    let printed = output(
        r#"
        box("fine", 1)
        cylinder("rod", {r = 0.1, h = 1, seg = 8, at = {2, 0, 0}})
        print(#lint(), lint("rod", {strict = true})[1].text)

        local tray = box("tray", 1)
        tray:faces("top"):delete()
        local found = lint(tray)
        print(found[1].fault, found[1].text, #found)
        found[1].part:fill()
        print(#lint(tray), tray:repair())

        -- Broken in several ways
        local crate = box("crate", 1)
        crate:faces("front"):split()
        crate:flip()
        crate:join(box("copy", 1))
        for _, found in lint(crate) do print(found.fault, found.part) end
        print(crate:repair())
        print(#lint(), crate:stats().closed, crate:stats().volume)

        -- Distances are measured in the scene, also in a group
        local part = box("part", 1)
        part:faces("top"):split():move({0, 0.001, 0})
        local all = group("all", {part}):scale(10)
        print(#lint(all), all:repair(), all:repair({distance = 0.02}), #lint(all))
        "#,
    );
    assert_eq!(
        printed,
        [
            "0 rod 8 edges of a round side look hard at 45 degrees: more seg or shade()",
            "hole tray 1 hole with 4 edges, the back of the faces is visible: fill() or solidify() 1",
            "0 {}",
            "seam 8 edges of crate",
            "inverted 6 faces of crate",
            "{copies=6, seams=4, turned=6}",
            "0 true 1",
            "1 {} {seams=4} 0",
        ]
    );
    assert_eq!(
        failure(r#"group("g"):repair()"#),
        "test.luau:1: repair: the object has no mesh to repair"
    );
}

#[test]
fn inspections_and_exports_report_faults() {
    let mut scene = Scene::new();
    try_run(&mut scene, r#"box("crate", 1)"#).unwrap();
    assert!(!inspect::scene(&scene).contains('!'));
    let source = r#"
        for i = 1, 4 do
            box("tray" .. i, {1, 0.5, 1, at = {2 * i, 0, 0}}):faces("top"):delete()
        end
    "#;
    try_run(&mut scene, source).unwrap();
    let fault = "1 hole with 4 edges, the back of the faces is visible: fill() or solidify()";
    let text = inspect::scene(&scene);
    assert!(
        text.ends_with(&format!("\n! tray1 .. tray4 (4x) {fault}")),
        "{text}"
    );
    let text = inspect::object(&scene, scene.find("tray2").unwrap()).unwrap();
    assert!(text.ends_with(&format!("\n! tray2 {fault}")), "{text}");

    // Only parts that just miss another one
    let source = r#"
        box("top", {1, 0.05, 1, at = {0, 5, 20}})
        box("leg", {0.1, 0.5, 0.1, at = {0, 4.7, 20}})
        get("crate"):duplicate("lid"):scale({1, 0.1, 1}):move(0, 0.6, 0)
    "#;
    let mut other = scene.clone();
    try_run(&mut other, source).unwrap();
    let text = inspect::scene(&other);
    assert!(
        text.ends_with("! top floats, 0.025 from leg\n! leg floats, 0.025 from top\n! lid floats, 0.05 from crate"),
        "{text}"
    );

    let directory = std::env::temp_dir().join(format!("clai-faults-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let settings = Settings {
        files: Some(FileAccess::new(&directory, &[]).unwrap()),
        ..Settings::default()
    };
    let source = r#"export("a.glb") export("a.obj") export("crate.obj", {get("crate")})"#;
    let report = run(&mut scene, "test.luau", source, &settings).unwrap();
    std::fs::remove_dir_all(&directory).unwrap();
    assert_eq!(
        report.warnings,
        [format!("export: tray1 .. tray4 (4x) {fault}")]
    );
}

#[test]
fn floating_and_overlapping_parts_are_found() {
    let printed = output(
        r#"
        local desk = box("desk", {1, 0.7, 1, anchor = "bottom"})
        print(#floating(), #overlaps())
        local lamp = group("lamp", {at = {0, 0.75, 0}})
        box("foot", {0.1, 0.02, 0.1, anchor = "bottom", parent = lamp})
        cylinder("pole", {r = 0.01, h = 0.3, seg = 8, at = {0, 0.01, 0}, anchor = "bottom", parent = lamp})
        for _, part in floating() do print(part.objects, part.distance, part.nearest) end
        print(#floating(lamp))
        lamp:move(0, -0.06, 0)
        print(#floating())
        for _, found in overlaps() do print(found) end
        print(#overlaps({depth = 0.01}), #overlaps({desk, "foot"}))
        "#,
    );
    assert_eq!(
        printed,
        [
            "0 0",
            "{foot (8v 6f), pole (16v 10f)} 0.05 desk (8v 6f)",
            "0",
            "0",
            "{a=desk (8v 6f), b=foot (8v 6f), center={0, 0.695, 0}, depth=0.01}",
            "{a=foot (8v 6f), b=pole (16v 10f), center={0, 0.705, 0}, depth=0.01}",
            "0 1",
        ]
    );
}

#[test]
fn expectations_become_warnings() {
    let mut scene = Scene::new();
    let report = try_run(
        &mut scene,
        r#"
        box("top", {1, 0.04, 1, at = {0, 0.7, 0}})
        for i = 1, 4 do
            local x, z = (i % 2) * 0.8 - 0.4, (i // 3) * 0.8 - 0.4
            cylinder("leg" .. i, {r = 0.03, h = 0.6, at = {x, 0, z}, anchor = "bottom"})
        end
        print(expect({size = {1, 0.72, 1}, tris = 600, clean = true, overlap = 0}))
        print(expect("top", {size = {1, 0.04, 1}, connected = true}))
        print(expect({size = {1, 0.8, 1}, tris = 100, connected = true}))
        get("top"):faces("top"):delete()
        box("block", 0.5)
        box("block2", 0.5)
        box("block3", 0.5)
        box("block4", 0.5)
        print(expect("top", {clean = true}), expect({"block", "block2", "block3", "block4"}, {overlap = 0.1}))
        "#,
    )
    .unwrap();
    assert_eq!(report.log, ["true", "true", "false", "true false"]);
    assert_eq!(
        report.warnings,
        [
            "expect: 508 triangles instead of up to 100, most of them in leg1 .. leg4 (4x) 496, top 12",
            "expect: the size is {1, 0.72, 1}, not {1, 0.8, 1}",
            "expect: top floats, 0.08 from leg1",
            "expect: block and block2 overlap by 0.5",
            "expect: block and block3 overlap by 0.5",
            "expect: block and block4 overlap by 0.5, and 3 more like this",
        ]
    );
    let error = try_run(&mut scene, "assert(expect({tris = 1}))").unwrap_err();
    assert!(
        error.message.contains("assertion failed"),
        "{}",
        error.message
    );
}

#[test]
fn details_are_reduced() {
    let printed = output(
        r#"
        local ball = sphere("ball", {r = 1, seg = 48})
        local all = ball:stats().triangles
        local copy = ball:duplicate("copy"):reduce({tris = 300})
        local fine = ball:duplicate("fine"):reduce({error = 0.01})
        print(copy:stats().triangles <= 300, copy:stats().closed)
        print(fine:stats().triangles < all, fine:stats().triangles > 300, ball:stats().triangles == all)

        -- Everything below an object and all instances
        local lamp = cylinder("lamp", {r = 0.1, h = 1, seg = 32})
        sphere("bulb", {r = 0.2, seg = 48, at = {0, 0.6, 0}}):parent(lamp)
        local other = lamp:instance("other")
        other:reduce({tris = 200})
        local bulb = lamp:children()[1]:stats().triangles
        print(lamp:stats().triangles + bulb <= 200, bulb == other:children()[1]:stats().triangles)

        -- The error is a length in the scene
        local big = sphere("big", {r = 1, seg = 48}):scale(10):reduce({error = 0.1})
        print(math.abs(big:stats().triangles / fine:stats().triangles - 1) < 0.1)

        -- Materials keep their border
        local sign = box("sign", {1, 1, 0.1, seg = 8})
        sign:faces("front"):tag("mat.metal")
        sign:reduce({tris = 12})
        print(#sign:faces("mat.metal"), sign:stats().triangles)
        "#,
    );
    assert_eq!(
        printed,
        ["true true", "true true true", "true true", "true", "1 12"]
    );
}

#[test]
fn hulls_surround_objects() {
    let printed = output(
        r#"
        local table = box("table", {1, 0.1, 1, at = {3, 1, 0}})
        for x = -1, 1, 2 do
            box("leg" .. x, {0.1, 1, 0.1, at = {3 + x * 0.4, 0.5, 0}}):parent(table)
        end
        table:rotate({0, 30, 0})
        local hulls = table:hulls()
        print(#hulls, hulls[1], hulls[3], #table:children())
        local volume = 0
        for _, hull in hulls do
            volume += hull:stats().volume
            hull:delete()
        end
        print(volume)
        local one = table:hulls(1, {verts = 6})[1]
        print(one:stats().verts, one:stats().closed)
        "#
        .replace(
            "near(",
            "(function(a, b, e) return (a - b).magnitude < e end)(",
        )
        .as_str(),
    );
    assert_eq!(
        printed,
        [
            "3 table_hull1 (8v 6f) table_hull3 (8v 6f) 2",
            "0.12",
            "6 true"
        ]
    );
}

#[test]
fn games_get_levels_and_hulls() {
    let directory = std::env::temp_dir().join(format!("clai-game-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let settings = Settings {
        files: Some(FileAccess::new(&directory, &[]).unwrap()),
        ..Settings::default()
    };
    let mut scene = Scene::new();
    let mut run = |source: &str| run(&mut scene, "test.luau", source, &settings);
    let source = r#"
        local post = cylinder("post", {r = 0.1, h = 1, seg = 64, at = {0, 0.5, 0}})
        sphere("knob", {r = 0.12, seg = 48, at = {0, 1, 0}}):parent(post)
        post:instance("post2"):move({1, 0, 0})
        box("crate", {1, at = {3, 0.5, 0}})
        print(export_game("a.glb"))
        export_game("b.glb", {"post"}, {lods = 100, hulls = 1, engine = "godot"})
        export_game("c.glb", {"post", "knob"}, {lods = {}, engine = "unreal"})
        export_game("d.obj", "crate", {lods = {}, hulls = 0, engine = "unreal"})
        print(import("d.obj", {unit = 1}):bounds().center)
    "#;
    let report = run(source).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let lines: Vec<&str> = report.log[0].lines().collect();
    assert_eq!(lines[2], "crate: LOD0 12 triangles, 1 hull");
    assert_eq!(lines[1], lines[0].replace("post", "post2"));
    assert!(
        lines[0].contains(", LOD3 ") && lines[0].ends_with(", 2 hulls"),
        "{}",
        lines[0]
    );
    // In centimetres with the front along X and Z up
    assert_eq!(report.log[1], "{0, 300, 50}");
    // Nothing of this stays in the scene, apart from what was imported
    assert_eq!(report.changes.len(), 6);

    let names = r#"
        local function names(object, before)
            print(before .. object:name())
            local children = object:children()
            table.sort(children, function(a, b) return a:name() < b:name() end)
            for _, child in children do names(child, before .. " ") end
        end
        while #find("*") > 0 do find("*")[1]:delete() end
        names(import("FILE"), "")
    "#;
    let mut names = |file: &str| run(&names.replace("FILE", file)).unwrap().log;
    let post = [
        "post",
        " post_LOD0",
        "  knob",
        " post_LOD1",
        "  post_LOD1.knob",
        " post_col1-convcolonly",
    ];
    assert_eq!(names("b.glb"), post);
    assert_eq!(
        names("c.glb"),
        ["post", " UCX_post_01", " UCX_post_02", " knob"]
    );
    let all = names("a.glb");
    assert!(all.contains(&"  post2_LOD3".to_owned()), "{all:?}");
    assert!(all.contains(&"  crate_col1".to_owned()), "{all:?}");
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn impossible_reductions_are_explained() {
    for (source, expected) in [
        (
            "box('a', 1):reduce()",
            "reduce: give 'tris', 'error' or both",
        ),
        (
            "box('a', 1):reduce({error = -1})",
            "reduce: the error must not be negative",
        ),
        ("group('a'):reduce({tris = 5})", "reduce: 'a' has no faces"),
        ("box('a', 1):hulls(0)", "hulls: 'max' must be at least 1"),
        (
            "box('a', 1):hulls(1, {verts = 3})",
            "hulls: 'verts' must be from 4 to 255, got 3",
        ),
        (
            "box('a', 1) export_game('a.glb', nil, {lods = {0}})",
            "export_game: 'lods' must be larger than 0",
        ),
        (
            "box('a', 1):decimate()",
            "object has no function 'decimate', did you mean 'reduce'?",
        ),
    ] {
        assert_eq!(failure(source), format!("test.luau:1: {expected}"));
    }
}

#[test]
fn surfaces_are_laid_flat() {
    let mut scene = Scene::new();
    try_run(
        &mut scene,
        r#"
        local crate = box("crate", {1, 0.6, 0.6})
        crate:edges({sharp = 30}):bevel(0.01)
        crate:unwrap()
        local wall = box("wall", {4, 2.5, 0.2, at = {3, 0, 0}})
        wall:unwrap({size = 2})
        box("plain", {1, at = {0, 0, 3}})
        local pole = cylinder("pole", {r = 0.1, h = 2, seg = 16, at = {0, 0, 6}})
        pole:faces("side"):edges({near = {0.1, 0, 6}}):seam()
        pole:unwrap()
        group("parts", {box("a", {1, at = {6, 0, 0}}), box("b", {1, at = {8, 0, 0}})}):unwrap()
        "#,
    )
    .unwrap();
    let stats = |name: &str| {
        let id = scene.find(name).unwrap();
        clai_uv::Stats::of(scene.node(id).unwrap().mesh().unwrap())
    };
    for (name, islands) in [("crate", 6), ("wall", 2), ("pole", 3), ("a", 6), ("b", 6)] {
        let stats = stats(name).unwrap();
        assert_eq!(stats.islands, islands, "{name}");
        assert!(stats.stretch < 1.05 && stats.unmapped == 0, "{name}");
    }
    assert!(stats("plain").is_none());

    let details = |name: &str| inspect::object(&scene, scene.find(name).unwrap()).unwrap();
    let text = details("wall");
    assert!(
        text.contains("uv: 2 islands, repeats every 2 m, stretch 1.00"),
        "{text}"
    );
    let text = details("crate");
    assert!(text.contains("% of the image"), "{text}");
    assert!(!details("plain").contains("uv: "));

    // The seam is where it was marked
    let pole = scene.node(scene.find("pole").unwrap()).unwrap();
    let pole = pole.mesh().unwrap();
    let upright = pole.edges().filter(|&e| {
        let [a, b] = pole.edge_verts(e).map(|v| pole.point(v));
        pole.is_uv_seam(e) && (a.y - b.y).abs() > 1.0
    });
    let upright: Vec<_> = upright.map(|e| pole.edge_verts(e)).collect();
    assert_eq!(upright.len(), 1);
    assert!(pole.point(upright[0][0]).x > 0.09);
}

#[test]
fn instances_share_their_texture_coordinates() {
    let mut scene = Scene::new();
    try_run(
        &mut scene,
        r#"
        local post = box("post", {0.1, 1, 0.1})
        local other = post:instance("other"):move(1, 0, 0)
        group("posts", {post, other}):unwrap()
        "#,
    )
    .unwrap();
    for name in ["post", "other"] {
        let node = scene.node(scene.find(name).unwrap()).unwrap();
        assert!(node.mesh().unwrap().uvs().is_some(), "{name}");
    }
    let others = scene.instances(scene.find("post").unwrap()).unwrap();
    assert_eq!(others, [scene.find("other").unwrap()]);
}

#[test]
fn objects_share_images() {
    // A mirrored object, a scaled one and instances, of which each mesh counts once
    let source = r#"
        local lamp = group("lamp")
        local foot = cylinder("foot", {r = 0.1, h = 0.2, parent = lamp})
        foot:faces("top"):tag("mat.metal")
        box("arm", {0.05, 0.6, 0.05, at = {0.2, 0.3, 0}, parent = lamp}):scale({-2, 1, 1})
        local bolt = cylinder("bolt1", {r = 0.01, h = 0.02, parent = lamp})
        bolt:instance("bolt2"):move(0.1, 0, 0)
        local crate = box("crate", 0.4)
        for _, by in {"all", "object", "material", "all"} do
          local result = pack({lamp, crate}, {image = 512, by = by})
          print(by, result.images, result.islands, result.used > 0.4)
        end
    "#;
    let mut scene = Scene::new();
    let output = try_run(&mut scene, source).unwrap();
    assert_eq!(
        output.log,
        [
            "all 1 18 true",
            "object 2 18 true",
            "material 2 18 true",
            "all 1 18 true"
        ]
    );
    let densities = ["foot", "arm", "bolt2", "crate"].map(|name| {
        let id = scene.find(name).unwrap();
        let mut mesh = clai_mesh::Mesh::clone(scene.mesh(id).unwrap());
        mesh.transform(&scene.world(id).unwrap());
        clai_uv::Stats::of(&mesh).unwrap().density
    });
    for density in densities {
        assert!((density / densities[0] - 1.0).abs() < 1e-6, "{densities:?}");
    }
}

#[test]
fn impossible_textures_are_explained() {
    for (source, expected) in [
        (
            r#"box("a", 1):unwrap({seams = "only"})"#,
            "mark more seams there or leave out seams",
        ),
        (
            r#"box("a", 1):unwrap({padding = 500})"#,
            "the padding must be from 0 to a tenth of the image",
        ),
        (r#"pack(group("empty", {}))"#, "the objects have no faces"),
        (
            r#"pack(box("a", 1), {image = 64, density = 100})"#,
            "the islands do not fit into 64 pixels with 100 for each metre, at most with",
        ),
        (
            r#"pack(box("a", 1), {density = 0})"#,
            "the density must be larger than zero",
        ),
        (
            r#"box("a", 1):faces("top"):adjust_uv({scale = 2})"#,
            "there are no texture coordinates yet, use unwrap or project first",
        ),
        (
            r#"box("a", 1):unwrap({size = 0})"#,
            "the size must be larger than zero",
        ),
        (
            r#"box("a", 1):project("box", {size = -1})"#,
            "the size must be larger than zero",
        ),
        (
            r#"box("a", 1):project("plane", {axis = {0, 0, 0}})"#,
            "the axis must not be zero",
        ),
        (r#"box("a", 1):project("cube")"#, "box"),
        (
            r#"group("empty", {}):unwrap()"#,
            "the group has no objects with faces",
        ),
    ] {
        let message = failure(source);
        assert!(message.contains(expected), "{source}: {message}");
    }
}
