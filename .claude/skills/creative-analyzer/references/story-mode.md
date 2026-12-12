# Story mode (`rca briefs --ai-story --no-voiceover`)

Plain UI-only ads felt flat to this user. They want small stories with AI people and settings, on-screen text and music only, and enough scenes.

The prompt adds rules 9–10; the check enforces them.

- **Scenario per brief.** `setting` gives place, time, light and mood. `situation` is an everyday moment the profile's audience knows: a feeling or small problem, then discovering the app, then the payoff and a reaction. Use a different situation per concept, and make it readable without words.
- **Scene sources.** Every scene gets `"source"`:
  - `ai`: people and settings Muse generates;
  - `app`: real assets;
  - `graphic`: text cards and the end card.
- **Minimums.** At least 2 `ai` scenes, and at least one `app` demo with a real screenshot or recording. At least 5 scenes for 15 s, none longer than 4 s.
- **AI scenes never draw the app UI.** Show the phone from the back, blur its screen, cut to an `app` scene, or composite the real screenshot onto the screen (then set `asset_id`).
- **Characters.** Design them for the situation, the way the user's reference KOC prompt does. Declare them once in top-level `characters`, then put their ids in each scene's `character_ids`. Use at most 3 per batch.
  - `character_id`: a short ASCII name, e.g. `mai`.
  - `role`: what they are in the story.
  - `description`: a fictional adult (18+). Give gender, age, build, face shape, hair style and colour, eye colour, skin, and personality, in enough detail to generate an original photo.
  - `wardrobe`: trendy Gen-Z fashion that suits the app's audience. Crop tops, off-shoulder tops, shorts or bike shorts and sneakers are fine. Never underwear, swimwear or suggestive poses.
  - `form`: the fields that fill `templates/character_photo.json`, the form for the original photo. Fill in every one, in English; see below.
  - Never base a character on a real or famous person.
- **Prompt text.** `prompt_en` names characters by id. The export adds the line that keeps each one identical to their character sheet, and the no-voice line.
- **No voice.** Set every `voiceover` and the brief's `voice` to null. Keep on-screen text short enough to read during its scene. `music` describes the beat per section.

## Scenario variety

The user wants many different situations, not one story told three ways. Per batch:

- **Spread the situations** over different places and relationships: meeting someone new (bookshop, café), a day out (boardwalk, fair), study (library, campus), shopping (mall kiosk), a group outing (picnic, road trip), night-in (sleepover), plus solo moments (desk, morning/evening mood). No two concepts share a setting.
- **Tie each story to one verified feature** so the variants test different reasons to install: buddies, patterns, colours and percent, ready-made sets, "on every screen", shortcuts (screenshot, lock, home…).
- **Vary the hook type** across concepts: an awkward or funny moment, a tease from a friend, a problem caption, a mood shot, a snatch-the-phone gag.
- **Rotate the cast**: solo, two friends, a new acquaintance, a group of three (at most 3 characters per batch).
- Each concept is exported in all ratios, so 13 concepts give 39 videos.
- Writing many briefs by hand is error-prone: generate them with a small node script in the scratchpad that builds the storyboard timings, `asset_ids` and `prompt_en` from a compact scene list, then run `rca check`.

## Story content vs app content

Keep two layers apart in every brief:

- **The story** (`ai` scenes): people, places, style and culture chosen to catch the audience. It may be anime-styled, fandom-themed or comic. It does not have to be a feature of the app.
- **The app** (`app` scenes): only the real UI and the app's own buddies, from attached assets. Never put story characters into the app UI or the status bar, never claim the app contains them, and never imply a partnership or endorsement.

Do not drop a creative idea because its story uses a theme the app itself lacks. Judge the rights to each story element separately, warn specifically, and offer the closest safe version.

## The app inside the story (default structure)

The second Muse video for Cutie Charge c1 had natural acting but failed anyway: the app scenes were screenshots floating on a purple background, nobody touched the phone, and the "problem" was only a caption. The viewer never saw what was wrong or what changed. Every story brief follows this shape:

1. **Hook** (`ai`, ~2.5 s): the situation.
2. **Problem on her own phone** (`ai`, ~2 s): close-up of the phone in the character's hand, screen toward the camera, showing only a plain lock screen with a default grey Android status bar. A generic default bar is not the app's UI, so Muse may draw it.
3. **She uses the app** (`app`, ~3 s): over her shoulder in the same place, her hand holds the phone and the real recording or screenshot is composited onto its screen; her thumb taps along.
4. **Result on that phone** (`app`, ~2.5 s): the same in-hand shot with the decorated bar from a real screenshot.
5. **Reaction** (`ai`, ~3 s): a friend sees it; small, natural reaction.
6. **End card** (`graphic`, 2 s).

Never show app assets as a floating slideshow cut away from the story. The negative prompt allows the plain default bar in AI shots and still bans any drawn Cutie Charge UI. Cutie Charge's `work/build.cjs` has a `story()` helper that builds this shape from a compact spec.

## Motion graphics (the user wants them in every ad)

Plain captions and bare screen footage looked flat to the user. Describe a graphic layer in each scene's `visual` ("Motion graphics: ...") and a caption style once in `prompt_en`:

- **Kinetic captions**: pop in with a bouncy scale-up as a rounded pill with an outline in the brand colours, the key word in an accent colour, a tiny doodle, a quick slide out; upper third, away from the UI.
- **Problem shot**: a hand-drawn circle around the plain status bar with an arrow and a short bubble ("so plain…").
- **App shots**: a ripple ring on every tap; speech bubbles with arrows that point at exactly what is being tapped (pattern grid, battery grid, slider, buddy, shortcut row) with 1–3 word labels; a short outline glow on the picked item.
- **Result shot**: a magnifier lens over the status bar, a "New bar!" bubble, small doodles around it.
- **Reaction shot**: a few flat heart or star doodles that pop and fade.
- Overlays are flat graphics on top of the footage: they point at the real UI but never cover or redraw it. List every bubble label exactly; the negative prompt allows only the listed captions and bubble labels.

## Acting in live-action AI shots

The first Muse video (Cutie Charge c1, December 2026) came back with meme faces (open-mouth horror, hand on cheek), both girls raising glossy black phones over their heads in unison, and posed gestures. Every one of those came from a word in the brief: "gasps in mock horror", "comic zoom", "like light sticks". Muse plays emotion words at full volume.

- Write the smallest real version of each reaction: a raised eyebrow, a short laugh, a glance from the phone to a friend, a nudge. One action per shot.
- Never: gasp, scream, squeal, pout, dramatic, jaw drop, doubles over, jumps for joy, heroic, in unison or at the same time, comic zoom, speed lines, sparkles, confetti. `rca check` warns on these in live-action scenes; anime-style scenes (with "anime" in the visual) are exempt.
- Phones: an ordinary Android phone in a simple case, held in one hand at chest height, screen tilted away. Not held up high, not glossy black slabs.
- Camera: "handheld phone footage at eye level, filmed by a friend", not cinematic lighting, bokeh or floating effects.
- People do not pose for the camera or move in sync; give each person their own action and timing.
- The export's prompt carries one realism line for this; keep it in every story brief.

## Anime and fandom stories

The user targets anime fans. Default to a few anime concepts per batch (about 4 of 13), mixed with everyday ones.

- **Fine by default**: anime or chibi art style (a style is not owned), fan culture (cons, cosplay of original designs, merch shelves of original figures, binge nights, drawing an OC), common tropes (magical-girl transformation, rooftop at sunset, sweat-drop gags), original anime characters designed for the ad, and the cast redrawn in anime style with their identity kept (hair, eyes, outfit, mark).
- **Needs a licence**: a franchise character by name or a recognisable lookalike (signature costume, scar, colours), and franchise logos, titles or music. Commercial ads get no fan-art exemption; TikTok and Meta reject unlicensed IP and rights holders can file takedowns against the ad account and the store listing. Allow such a character only if `profile.licensed_ip` lists the franchise; otherwise replace it with an original character in the same vibe and say so in the report.
- Shows on screens in the story (TV, laptop) play an anime-style show with original characters, never a real series.
- The negative prompt bans existing franchise characters and lookalikes, allows anime style and the original characters described, and bans any anime character in the app UI or status bar. Add the matching acceptance criterion.

## Getting characters right

The character photo decides whether the whole batch looks real, and it took several rounds to learn this:

- **A complete form, not a paragraph.** The user's own KOC prompt is a structured form: positive, negative, and the face feature by feature. A loose paragraph ("naturally pretty creator, glossy wavy hair") leaves the model to fill the gaps with its average AI face. So the export builds step A from `form` in that same structure, and step B is the user's prompt verbatim.
  - **Face, one feature per field:** `face_shape`, `eyes`, `eyebrows`, `nose`, `lips`, `skin`, `hair`. Give shape, size, colour and one small irregularity each, as if describing a person in front of you: "the left lid sits a touch lower", not "bright eyes".
  - **`marks`:** exactly one, with its position. Asking loosely for moles once scattered six of them over a cheek.
  - **The photo:** one person standing upright, facing the camera, arms simple, small smile, in a plain place with flat daylight. Everything the sheet needs must be visible. The first form asked for a laughing turn at a desk with a plush toy and seven props: Muse shot it from above with a wide lens, and the result had a large head, a twisted body, a turned face and a staged room. Action and props belong in the video scenes, not here.
  - **Dose the realism.** The same form stressed pores, redness, shine and flyaways, and Muse exaggerated all of them into waxy red skin and wire-sharp hair. One quiet irregularity per feature is enough.
  - The check warns about beauty-ad words such as "perfect", "glossy" or "studio".

- **"Không thật" (fake).** Idealised words ("large round eyes", "full lips") and a studio setup gave a glassy AI portrait. Write ordinary features with 1–2 real quirks, such as a mole, uneven brows or a crooked tooth.
- **Real but plain.** The next try looked real, but the user wanted more appeal. Aim for a naturally pretty young creator or KOC: light makeup, styled hair, trendy outfit, flattering daylight, real skin.
- **Age.** Characters are adults who look 19–22, with the age stated. Never make a teen character in revealing clothes, even if asked; explain and offer a young adult instead.

If a photo still comes back looking generated, find the field that went wrong and change that one, instead of adding more realism words.

Lessons from mia (December 2026), now built into `templates/character_photo.json`:

- **Camera angle.** "Chest height" alone still gave a top-down shot with a big head and visible shoes. What works: a knee-up, eye-level shot from about 3 m, with checks the result must pass (no shoes, at most a thin strip of floor, vertical door frames, head about 1/7 of the height) and top-down/selfie words in the negative.
- **Setting.** "A plain corner" pulls the camera close and down. Have the person stand about a metre in front of a plain wall.
- **Left and right** mean the subject's own; say so, or accessories land on the wrong side.
- **Do not over-steer colour.** "A faint green ring" turned hazel eyes bright green. Name the main colour plainly.
- **Freckles spread.** Any freckle wording spread them over both cheeks. Leave them out unless they matter, and say "no freckles anywhere".
- **Fix the character, not the template**, once the angle is right: each new run fixes one detail and breaks another. When the user accepts a photo, update that character's `description` and `form` to match it, because `muse_input.json` sends the text description with the videos.

TikTok and Meta ask advertisers to label realistic AI-generated people. Mention it in the report so the user can set the label when uploading.

Muse can film hands and phones, but the screen it draws is not the real app. That is why real UI stays in `app` scenes.
