# ClAI - Headless Mesh Modeller für AI Agenten

## Hintergrund
AI Agenten können inzwischen sehr gut 3D Modelle erstellen, insbesonds im Kombination mit 3D Modellingsoftware wie Blender, allerdings erzeugt Blender einen gewissen Overhead, wie bei Benutzeroberfläche oder dem MCP Interface was meist über Python läuft und unnötig viele Token verbraucht. ClAI (Wortspiel mit Clay (Englisch fuer Ton) und AI → AI) soll eine schlanke, schnelle und tokenoptimierte Version sein mit der AI Agenten effizient meshbasierte 3D Objekte erstellen und texturieren koennen.

## Eigenschaften
- Zielplattformen: Windows, Linux, MacOS
- Sprache: Rust
- User Interface: Kein Grafisches, außer einem bei Bedarf zuschaltbaren Vorschauviewport damit der Nutzer die Ergebnisse kontrollieren kann
- Mesh (Polygonnetz) basiert für 3D Assets in Spielen, Renders, Videos usw. Keine CAD funktionalitaet mit NURBS
- Grundfunktionen: Modellierung, UV Unwarpping, Texturierung
- Import und Export in alle gängigen 3D Formate (obj, fbx, stl, gltf, usw)
- Optimiert fuer die Verwendung mit AI Agents, eingebaute Funktionen unterstützen die AI Agenten bei der Modellierung, Texturierung  und UV  Unwrap, um bessere Ergebisse zu erzielen
- Eingebaute MCP Schnittstelle mit der der AI Agent tokenoptimiert kommunizieren kann
- Später Erweiterung in Richtung Animation (nicht Teil dieses Plan, nur mit andenken)

Bei den Funktionen überlege dir welche eingebauten Funktionen dir helfen bessere 3D Modelle zu erstellen und zu texturieren
Erstelle auch einen Skill für die Agenten damit sie das Tool effizient nutzen können.

## Planung
Das ist ein umfangreiches Projekt, plane daher die Schrittweise Implmentierung, inkl Tests und Dokumentation (README.md, weitere in /Doc).
Angefangen bei der Modellierung, dann UV Unwrap, zum Schluss Texturierung, mit sinnvollen Unterschritten. Nach jedem Schritt soll eine lauffähige Version zum testen entstehen.
Bei nicht festgelegten Eigenschaften, Features und Unklarheiten frage nach. 

## Hinweise:
- Code inkl. Kommentare und Dokumentation in Englisch, nur der Chat im Harness ist auf Deutsch