# Example: the front-yard rig

`examples/plans/front-yard.json` describes this install. It is example data,
not something built into Marquee.

| Where | Product | Catalog model | Mode / tier |
|---|---|---|---|
| Roof line | Govee Permanent Outdoor Lights Pro **H706C** | `govee-h706c` | `razer` T1 if the probe confirms it, else `ptreal` T2 |
| Porch + side door sconces | Govee bulb **H6004** ×3 (count assumed) | `govee-h6004` | `colorwc` T2 |
| Up-light / wall wash | Govee outdoor spotlight **H8066** ×4 (count assumed) | `govee-h8066` | `colorwc` T2 over LAN (LAN control confirmed) |
| Pathway | Govee Outdoor Ground Lights 2 **H7052** (15 lights) | `govee-h7052` | `razer`/`ptreal`, probe to confirm |
| String lights ×2 | Lutron Caséta outdoor smart plugs | `caseta-outdoor-plug` | on/off, T4 |
| Show audio + 6 outlets | Sylvania LiteTunes via lumitunes | `litetunes-light`, `litetunes-outlet` ×6, `litetunes-speaker` | T4 |

Positions in the plan are placeholders: redraw them in the Add device
wizard, or edit the plan before applying it.

## Bring-up

```sh
marquee -p ./project setup apply examples/plans/front-yard.json
marquee -p ./project setup resolve govee          # LAN Control must be on for each light
marquee -p ./project setup connect lutron-caseta bridge=192.168.x.y   # press the bridge button first
marquee -p ./project setup resolve lutron-caseta
marquee -p ./project setup connect lumitunes url=http://lumitunes:8080
marquee -p ./project serve
```

Then, in the web app:

1. **Devices → Test** each light. For the roof line and path lights, try the
   `razer` mode first; if the test pattern doesn't show red, green and blue
   sections, switch the mode to `ptreal`.
2. **Calibrate** each light and the LiteTunes speaker.
3. Set the roof line's segment count to match what the Govee app shows. The
   plan assumes 20; Govee doesn't publish the number for the H706C.

## Scene roles

To let scenes treat each part of the house differently, add roles to
`layout.json` (or set them in the editor's *Scene library → Lighting
roles*):

```json
"roles": {
  "roofline": ["roof"],
  "architectural_uplighting": ["wash"],
  "pathway": ["path"],
  "entrance_lantern": ["sconces"],
  "seasonal_decoration": ["strings"]
}
```

The Caséta string-light plugs are on/off only, so scenes switch them on and
never try to colour them. See `docs/themes.md`.
