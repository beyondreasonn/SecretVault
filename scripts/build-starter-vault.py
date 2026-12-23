#!/usr/bin/env python3
"""Build the deterministic SecretVault starter vault (files, manifest, checksums, ZIP).

All people, companies, projects and examples are fictional. Run from anywhere:

    python3 scripts/build-starter-vault.py

The generated folder is `starter-vault/` and the importable archive is
`dist/SecretVault-Starter-Vault-v1.0.0.zip`.
"""
from __future__ import annotations

import hashlib
import json
import re
import shutil
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VAULT_DIR = ROOT / "starter-vault"
DIST_DIR = ROOT / "dist"
VERSION = "1.0.0"
VAULT_ID = "secretvault-starter-v1"
TITLE = "SecretVault Starter Vault"
DESCRIPTION = (
    "A fictional, ready-to-import Second Brain: eleven organized categories, "
    "twelve reusable templates and clearly fictional sample notes. No real "
    "personal data, credentials or private material is included."
)
CATEGORIES = [
    "Inbox",
    "Personal Knowledge",
    "Projects",
    "Goals and Planning",
    "Notes and Ideas",
    "Research",
    "Learning and Education",
    "Work and Productivity",
    "Reference Library",
    "Daily and Weekly Reviews",
    "Archive",
]


def note(title: str, kind: str, tags: list[str], body: str, template: bool = False) -> str:
    tag_list = ", ".join(tags)
    tmpl = "\ntemplate: true" if template else ""
    return (
        f"---\ntitle: {title}\nkind: {kind}\ntags: [{tag_list}]{tmpl}\n---\n\n"
        f"# {title}\n\n{body.strip()}\n"
    )


FILES: dict[str, tuple[str, str, list[str], str, bool]] = {
    "Inbox/inbox-guide.md": (
        "Inbox: How to Triage Quickly",
        "note",
        ["inbox", "workflow"],
        "The Inbox is a temporary landing place, not a permanent home. Capture first; "
        "organize later in a short, calm review.\n\n"
        "## A simple triage pass\n\n"
        "1. Read the note once without editing.\n"
        "2. Ask: is this actionable, reference material, or disposable?\n"
        "3. Move actionable items into a project; move durable ideas into Personal Knowledge "
        "or Reference Library.\n"
        "4. Add one or two tags so the note can be found from another angle.\n\n"
        "## Empty-inbox ritual\n\n"
        "Spend ten minutes at the end of the day clearing the inbox. If a note needs more "
        "thought than ten minutes allows, schedule a specific block instead of leaving it "
        "unfinished in the inbox.\n\n"
        "> Fictional workflow example for the SecretVault starter vault.",
        False,
    ),
    "Inbox/quick-capture-example.md": (
        "Quick Capture: Library Card Idea",
        "note",
        ["capture", "idea"],
        "A library card should do more than list books: it could suggest one short podcast "
        "episode or essay for each topic on the card. This is a raw idea, captured before "
        "it disappears.\n\n"
        "## Next step\n\n"
        "On Friday, compare this idea with the community-learning project brief and decide "
        "whether it belongs in the pilot.\n\n"
        "> Fictional capture example.",
        False,
    ),
    "Personal Knowledge/second-brain-principles.md": (
        "Second Brain Principles",
        "note",
        ["pkm", "principles"],
        "A second brain works best when it reduces friction instead of becoming another "
        "chore. These five principles keep the system light.\n\n"
        "1. **Capture what resonates.** Save the thought, quote or question that made you pause.\n"
        "2. **Write for your future self.** Add enough context that the note still makes sense "
        "six months from now.\n"
        "3. **Prefer small, linked notes.** A focused note is easier to reuse than a long archive.\n"
        "4. **Review in small loops.** Daily and weekly reviews catch drift before it becomes mess.\n"
        "5. **Let structure emerge.** Start with broad categories; add projects and tags only "
        "when they earn their keep.\n\n"
        "## Reflection prompt\n\n"
        "Which part of my current note-taking process creates the most friction, and what is "
        "one small change I can test this week?\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Personal Knowledge/personal-knowledge-map.md": (
        "Personal Knowledge Map",
        "concept",
        ["map", "pkm"],
        "This map is a starting point for organizing durable understanding. Treat it as a "
        "living table of contents rather than a rigid folder rule.\n\n"
        "| Area | What belongs here | Example |\n"
        "| --- | --- | --- |\n"
        "| Learning | Explanations you can teach | Feynman-style summaries |\n"
        "| Research | Questions, sources and evidence | Literature briefs |\n"
        "| Decisions | Choices and the reasoning behind them | Decision records |\n"
        "| Projects | Active outcomes with a finish line | Pilot planning notes |\n\n"
        "## Linking habit\n\n"
        "When a new note connects to an existing idea, mention that idea by name in a short "
        "paragraph. Over time, these references become a knowledge graph.\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Projects/project-index.md": (
        "Projects: Index and Conventions",
        "note",
        ["projects", "index"],
        "Each active project gets one overview note and a small set of working notes. Keep "
        "projects outcome-focused: if there is no finish line, it may be an area of "
        "responsibility rather than a project.\n\n"
        "## Conventions\n\n"
        "- **Overview:** goal, why it matters, owner, next checkpoint.\n"
        "- **Working notes:** meeting notes, research and drafts linked from the overview.\n"
        "- **Review cadence:** check active projects during the weekly review.\n\n"
        "## Current fictional projects\n\n"
        "- Orbit Community Library pilot (see the sample project note).\n"
        "- Personal learning rhythm (tracked in Goals and Planning).\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Projects/sample-project-orbit.md": (
        "Sample Project: Orbit Community Library Pilot",
        "project",
        ["project", "sample", "orbit"],
        "**Status:** Active · **Fictional owner:** Sam Rivera · **Target checkpoint:** end of quarter\n\n"
        "## Goal\n\n"
        "Test a six-week community library pilot that combines a small book club with a "
        "weekly learning prompt. Success means twelve participants complete at least four "
        "weekly reflections and three participants volunteer to host a session.\n\n"
        "## Why it matters\n\n"
        "The library wants to learn whether lightweight social rituals increase repeat "
        "visits and help members connect ideas across books.\n\n"
        "## Milestones\n\n"
        "- [x] Draft a one-page pilot brief (fictional example).\n"
        "- [ ] Recruit two volunteer hosts from the friends-of-the-library group.\n"
        "- [ ] Run a two-week sign-up experiment at the front desk.\n"
        "- [ ] Hold a retrospective and write a decision record.\n\n"
        "## Risks and assumptions\n\n"
        "- **Assumption:** people prefer short weekly prompts over long reading lists.\n"
        "- **Risk:** the pilot may overlap with existing book-club programming.\n"
        "- **Mitigation:** keep the pilot schedule visible and coordinate with staff early.\n\n"
        "> All names, organizations and details are fictional.",
        False,
    ),
    "Goals and Planning/quarterly-goals-sample.md": (
        "Quarterly Goals: Sample Planning Note",
        "note",
        ["goals", "planning"],
        "This sample shows how to translate a broad intention into a few measurable goals.\n\n"
        "## Theme\n\n"
        "**Build a calmer, more consistent learning practice.**\n\n"
        "## Goals\n\n"
        "1. Complete four book-summary notes that include one practical experiment each.\n"
        "2. Hold a twenty-minute weekly review in ten of twelve weeks.\n"
        "3. Publish two short internal learning memos for the fictional library team.\n\n"
        "## Leading indicators\n\n"
        "- Number of calendar blocks reserved for reading and reflection.\n"
        "- Number of unfinished inbox items older than seven days.\n\n"
        "## Monthly checkpoint questions\n\n"
        "- What is working that I should protect?\n"
        "- What should I stop doing or shrink?\n"
        "- What is the smallest next step for the weakest goal?\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Goals and Planning/weekly-planning-ritual.md": (
        "Weekly Planning Ritual",
        "note",
        ["planning", "ritual"],
        "A twenty-minute planning session can set the tone for the week without turning "
        "into a long planning project.\n\n"
        "## Five steps\n\n"
        "1. **Clear:** empty the inbox and note anything urgent.\n"
        "2. **Review:** look at active projects and pick at most three priorities.\n"
        "3. **Protect:** block two focus sessions for the most important work.\n"
        "4. **Prepare:** collect materials for the first focus session.\n"
        "5. **Close:** write one sentence about what a good week would look like.\n\n"
        "## Gentle rule\n\n"
        "If the week goes sideways, return to the three priorities and renegotiate them "
        "explicitly. Plans are guides, not debts.\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Notes and Ideas/idea-parking-lot.md": (
        "Idea Parking Lot",
        "note",
        ["ideas", "incubator"],
        "Park half-formed ideas here so they don't crowd active projects. Revisit once a "
        "month and promote only the ideas that still create energy.\n\n"
        "## Ideas\n\n"
        "- **Library card prompts:** add a tiny learning prompt to each printed card.\n"
        "- **Walking audio notes:** record a two-minute voice reflection after a walk and "
        "turn it into a weekly digest.\n"
        "- **Template swap:** trade one organization template with a friend for a month and "
        "compare what changed.\n"
        "- **Question of the week:** print one open question on the library whiteboard.\n\n"
        "## Promotion checklist\n\n"
        "- [ ] Does this idea have a clear next experiment?\n"
        "- [ ] Is there room in the current season for it?\n"
        "- [ ] Who would be the fictional test audience or collaborator?\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Notes and Ideas/reading-notes-sample.md": (
        "Reading Notes: The Art of Noticing (Fictional Book)",
        "note",
        ["reading", "notes"],
        "**Fictional book:** *The Art of Noticing Small Things* by A. Example.\n\n"
        "## Big idea\n\n"
        "Attention is trainable. Small deliberate noticing exercises can make ordinary "
        "environments feel richer and more memorable.\n\n"
        "## Three useful ideas\n\n"
        "- **One-minute inventory:** name five details in the room you usually ignore.\n"
        "- **Open questions:** replace an opinion with a question for one conversation.\n"
        "- **Slow looking:** spend ten minutes with one object and write what changes.\n\n"
        "## Experiment\n\n"
        "Try the one-minute inventory before the Monday project sync for two weeks. Record "
        "whether it changes the quality of the meeting notes.\n\n"
        "> The book, author and examples are fictional.",
        False,
    ),
    "Research/research-brief-habit-formation.md": (
        "Research Brief: Habit Formation and Weekly Reviews",
        "document",
        ["research", "habits", "reviews"],
        "## Question\n\n"
        "What makes a weekly review easy to repeat, and which design choices reduce the "
        "chance of abandoning it?\n\n"
        "## Summary of fictional findings\n\n"
        "In this fictional example, reviews were more consistent when they had a fixed time, "
        "a short checklist, and a visible reward such as a cleared inbox. Long checklists "
        "reduced completion rates because they raised the perceived cost of starting.\n\n"
        "## Implications for a second brain\n\n"
        "- Keep the default review under twenty minutes.\n"
        "- Put the checklist in one place so there is no setup work.\n"
        "- End with one concrete change for the coming week.\n\n"
        "## Open questions\n\n"
        "- Does a weekly review work better on Friday afternoon or Monday morning?\n"
        "- Which single metric is most useful without creating pressure?\n\n"
        "> Fictional research sample; no real study or participants are represented.",
        False,
    ),
    "Research/source-evaluation-checklist.md": (
        "Source Evaluation Checklist",
        "note",
        ["research", "checklist"],
        "Use this checklist before relying on a source for a decision or a long-term note.\n\n"
        "## Questions to ask\n\n"
        "- **Who made this?** Is the author or organization identifiable?\n"
        "- **What is the evidence?** Are claims supported by examples, data or references?\n"
        "- **How current is it?** Does the date matter for this topic?\n"
        "- **What is the incentive?** Could the source benefit from a particular conclusion?\n"
        "- **What is missing?** Whose perspective or counterexample is absent?\n\n"
        "## Note-taking move\n\n"
        "Separate **claim**, **evidence**, and **my interpretation** in the note. This keeps "
        "future-you from mistaking a summary for a conclusion.\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Learning and Education/learning-plan-foundations.md": (
        "Learning Plan: Foundations of Community Rituals",
        "note",
        ["learning", "plan"],
        "## Learning goal\n\n"
        "Understand how simple group rituals create belonging and design a small pilot "
        "activity for the fictional library.\n\n"
        "## Path\n\n"
        "1. Read two introductory chapters and write a short summary of each.\n"
        "2. Interview two fictional staff members about past events.\n"
        "3. Sketch a six-week activity plan with clear roles and materials.\n"
        "4. Run a tiny test and capture observations in a weekly review.\n\n"
        "## Evidence of learning\n\n"
        "A one-page brief that someone else could use to run the activity, plus a list of "
        "questions that remain open.\n\n"
        "## Time budget\n\n"
        "Two forty-minute sessions per week for four weeks. If a session is missed, reduce "
        "scope rather than doubling up.\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Learning and Education/feynman-explanation-sample.md": (
        "Feynman Explanation: System Thinking (Fictional Example)",
        "concept",
        ["learning", "explanation"],
        "## Explain it simply\n\n"
        "A system is a group of parts that influence each other. Changing one part often "
        "changes the behavior of the whole, which is why a fix that works in isolation can "
        "fail in context.\n\n"
        "## Make a concrete analogy\n\n"
        "Think of a busy community kitchen. Adding a second oven only speeds up dinner if "
        "the prep counter and serving line can keep up. Otherwise, the new oven creates a "
        "longer queue somewhere else.\n\n"
        "## Where the analogy breaks\n\n"
        "People can adapt and coordinate in ways ovens cannot, so social systems need room "
        "for feedback and changing goals.\n\n"
        "## Teach-back prompt\n\n"
        "Where have I optimized one part of my weekly routine while creating a new "
        "bottleneck somewhere else?\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Work and Productivity/meeting-notes-example.md": (
        "Meeting Notes: Orbit Pilot Check-in (Fictional)",
        "conversation",
        ["meeting", "orbit", "sample"],
        "**Date:** fictional example · **Attendees:** Sam Rivera, Priya Nair, Eli Morgan (all fictional)\n\n"
        "## Agenda\n\n"
        "1. Review sign-up experiment results.\n"
        "2. Confirm volunteer host plan.\n"
        "3. Choose next checkpoint.\n\n"
        "## Discussion\n\n"
        "- The front-desk sign-up sheet was easy to miss; a small table card may help.\n"
        "- Two people expressed interest in hosting, pending a short orientation.\n"
        "- The group prefers a lightweight weekly prompt over a required reading list.\n\n"
        "## Decisions\n\n"
        "- Test the table card for two weeks before changing the sign-up form.\n"
        "- Hold a thirty-minute host orientation next Thursday.\n\n"
        "## Actions\n\n"
        "- [ ] Priya: draft the table-card copy and bring it to the next check-in.\n"
        "- [ ] Sam: send a calendar invite for the host orientation.\n"
        "- [ ] Eli: add a short prompt example to the pilot brief.\n\n"
        "> All participants and details are fictional.",
        False,
    ),
    "Work and Productivity/focus-block-template.md": (
        "Focus Block: A Lightweight Work Session",
        "note",
        ["productivity", "focus"],
        "A focus block is a short, protected appointment with one outcome. Keep it small "
        "enough to start without negotiation.\n\n"
        "## Before\n\n"
        "- Define the outcome in one sentence.\n"
        "- Close unrelated tabs and silence non-urgent alerts.\n"
        "- Put the needed file or notebook in one obvious place.\n\n"
        "## During\n\n"
        "- Work in a single twenty-five to forty-five minute block.\n"
        "- If a distraction appears, write it in the parking lot instead of chasing it.\n\n"
        "## After\n\n"
        "- Write one sentence about what changed.\n"
        "- Choose the next smallest step and schedule it if needed.\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Reference Library/glossary-second-brain.md": (
        "Glossary: Second Brain Terms",
        "note",
        ["reference", "glossary"],
        "**Second brain:** an external system for capturing, organizing and retrieving "
        "knowledge so you can think and act with less effort.\n\n"
        "**Inbox:** a temporary collection point for unprocessed notes.\n\n"
        "**Progressive summarization:** adding a little structure each time a note is "
        "revisited instead of trying to perfect it on first capture.\n\n"
        "**Project:** a short-term effort with a clear outcome or finish line.\n\n"
        "**Area:** an ongoing responsibility with no end date, such as health or a team.\n\n"
        "**Weekly review:** a short recurring session to clear inputs, review commitments "
        "and choose priorities for the next week.\n\n"
        "**Decision record:** a note that captures a choice, its context and the evidence "
        "behind it so future-you can understand why it was made.\n\n"
        "> Fictional reference sample.",
        False,
    ),
    "Reference Library/decision-record-example.md": (
        "Decision Record: Keep Weekly Prompts Short",
        "decision",
        ["decision", "orbit", "sample"],
        "## Context\n\n"
        "The Orbit pilot team considered two formats for the weekly reflection: a long "
        "guided worksheet or a single short prompt.\n\n"
        "## Decision\n\n"
        "Use one short prompt each week and keep the full worksheet available for anyone "
        "who wants more structure.\n\n"
        "## Options considered\n\n"
        "- **Long worksheet only:** richer detail, but higher effort and more drop-off risk.\n"
        "- **Short prompt only:** low friction, but may feel too open for some participants.\n"
        "- **Hybrid (chosen):** a single prompt as the default with an optional deeper guide.\n\n"
        "## Consequences\n\n"
        "- We will measure completion and qualitative feedback, not word count.\n"
        "- We may revisit the decision after the six-week pilot if prompts feel too thin.\n\n"
        "## Review date\n\n"
        "End of the fictional pilot quarter.\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Daily and Weekly Reviews/daily-note-example.md": (
        "Daily Note: A Calm Thursday (Fictional)",
        "note",
        ["daily", "review"],
        "## Focus\n\n"
        "Finish the pilot brief and take a twenty-minute walk without headphones.\n\n"
        "## Captured today\n\n"
        "- A library card prompt idea for the pilot.\n"
        "- One question from the reading: what makes a weekly ritual easy to repeat?\n\n"
        "## Reflection\n\n"
        "The brief went faster after I wrote the goal in one sentence. The walk helped me "
        "notice that the sign-up table needs a clearer visual cue.\n\n"
        "## Tomorrow\n\n"
        "- Draft the table-card copy.\n"
        "- Reply to the fictional volunteer hosts.\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Daily and Weekly Reviews/weekly-review-example.md": (
        "Weekly Review: Sample Reflection",
        "note",
        ["weekly", "review"],
        "## Wins\n\n"
        "- Finished the first draft of the Orbit pilot brief.\n"
        "- Kept two focus blocks and cleared the inbox twice.\n\n"
        "## Open loops\n\n"
        "- Table-card copy still needs a draft.\n"
        "- Schedule the fictional host orientation.\n\n"
        "## Inbox review\n\n"
        "Most notes were captured quickly and sorted into Projects, Learning or Ideas. One "
        "note moved to Archive because the question was resolved.\n\n"
        "## Next week's three priorities\n\n"
        "1. Test the sign-up table card.\n"
        "2. Run the host orientation.\n"
        "3. Write one learning summary from the reading notes.\n\n"
        "## One adjustment\n\n"
        "Protect the weekly review time on Friday afternoon instead of leaving it to chance.\n\n"
        "> Fictional sample note.",
        False,
    ),
    "Archive/archived-notes-guide.md": (
        "Archive: When and How to Archive",
        "note",
        ["archive", "workflow"],
        "Archive is for notes that are no longer active or relevant, but may still be useful "
        "as context. Archiving is not deleting: it keeps the knowledge available while "
        "reducing noise in everyday lists and searches.\n\n"
        "## Good candidates\n\n"
        "- Completed project notes after a short retrospective.\n"
        "- Old drafts superseded by a confirmed decision.\n"
        "- Reference notes about tools or events that are no longer in use.\n\n"
        "## Small ritual\n\n"
        "Before archiving, add one line explaining why it is safe to set aside. That line "
        "saves future-you from reopening an old decision without context.\n\n"
        "> Fictional sample note.",
        False,
    ),
    # ---------- reusable templates ----------
    "_Templates/general-note.md": (
        "General Note Template",
        "note",
        ["template", "general"],
        "## Context\n\n_Why does this note exist? What question or situation prompted it?_\n\n"
        "## Key points\n\n- \n- \n- \n\n"
        "## Details\n\n_Write the useful specifics here. Prefer plain language._\n\n"
        "## Next steps\n\n- [ ] \n\n"
        "## Related\n\n_Link to related notes or projects._\n",
        True,
    ),
    "_Templates/daily-note.md": (
        "Daily Note Template",
        "note",
        ["template", "daily"],
        "## Focus\n\n_One outcome that would make today worthwhile._\n\n"
        "## Captured today\n\n- \n\n"
        "## Reflection\n\n_What went well? What did I notice? What would I change?_\n\n"
        "## Tomorrow\n\n- [ ] \n",
        True,
    ),
    "_Templates/weekly-review.md": (
        "Weekly Review Template",
        "note",
        ["template", "weekly-review"],
        "## Wins\n\n- \n\n"
        "## Open loops\n\n- \n\n"
        "## Inbox and projects review\n\n- \n\n"
        "## Next week's three priorities\n\n1. \n2. \n3. \n\n"
        "## One adjustment\n\n_What single change will make next week lighter or clearer?_\n",
        True,
    ),
    "_Templates/project-planning.md": (
        "Project Planning Template",
        "project",
        ["template", "project"],
        "**Status:** Planning · **Owner:** _name_ · **Target checkpoint:** _date_\n\n"
        "## Goal\n\n_What does done look like?_\n\n"
        "## Why it matters\n\n_Connect the project to a larger purpose._\n\n"
        "## Scope\n\n**In scope:** \n\n**Out of scope:** \n\n"
        "## Milestones\n\n- [ ] \n- [ ] \n- [ ] \n\n"
        "## Risks and assumptions\n\n- \n\n"
        "## Next action\n\n_One concrete next step with a date._\n",
        True,
    ),
    "_Templates/meeting-notes.md": (
        "Meeting Notes Template",
        "conversation",
        ["template", "meeting"],
        "**Date:** _date_ · **Attendees:** _names_\n\n"
        "## Agenda\n\n1. \n2. \n\n"
        "## Discussion\n\n- \n\n"
        "## Decisions\n\n- \n\n"
        "## Actions\n\n- [ ] _Owner:_ _action_ _due date_\n",
        True,
    ),
    "_Templates/research-notes.md": (
        "Research Notes Template",
        "document",
        ["template", "research"],
        "## Question\n\n_What are you trying to understand?_\n\n"
        "## Sources\n\n- _Source, author, date_\n\n"
        "## Findings\n\n_Claim:_ \n\n_Evidence:_ \n\n_My interpretation:_ \n\n"
        "## Open questions\n\n- \n\n"
        "## Implications\n\n- \n",
        True,
    ),
    "_Templates/learning-notes.md": (
        "Learning Notes Template",
        "note",
        ["template", "learning"],
        "## Learning goal\n\n_What will you be able to explain or do?_\n\n"
        "## Explanation in my own words\n\n_Explain it simply, as if teaching a friend._\n\n"
        "## Example or analogy\n\n- \n\n"
        "## Where it gets tricky\n\n- \n\n"
        "## Practice and evidence\n\n- [ ] _Small exercise_\n\n"
        "## Questions to revisit\n\n- \n",
        True,
    ),
    "_Templates/book-summary.md": (
        "Book Summary Template",
        "note",
        ["template", "book"],
        "**Book:** _title_ · **Author:** _name_\n\n"
        "## One-sentence takeaway\n\n_What is the central idea?_\n\n"
        "## Key ideas\n\n1. \n2. \n3. \n\n"
        "## Favorite passage or example\n\n> _Quote or paraphrase_\n\n"
        "## How I might use this\n\n- [ ] _A small experiment_\n\n"
        "## Related notes\n\n- \n",
        True,
    ),
    "_Templates/idea-capture.md": (
        "Idea Capture Template",
        "note",
        ["template", "idea"],
        "## The idea\n\n_Describe it in two or three sentences._\n\n"
        "## What sparked it\n\n- \n\n"
        "## Why it might matter\n\n- \n\n"
        "## Smallest test\n\n_What could you try in under thirty minutes?_\n\n"
        "## Status\n\n- [ ] Parking lot\n- [ ] Ready to test\n- [ ] Promoted to project\n",
        True,
    ),
    "_Templates/goals-tracking.md": (
        "Goals Tracking Template",
        "note",
        ["template", "goals"],
        "## Theme\n\n_One phrase that describes the season._\n\n"
        "## Goals\n\n| Goal | Measure | Next step | Status |\n"
        "| --- | --- | --- | --- |\n|  |  |  |  |\n\n"
        "## Leading indicators\n\n- \n\n"
        "## Checkpoint notes\n\n_What is working, what needs to shrink, what changes next?_\n",
        True,
    ),
    "_Templates/decision-record.md": (
        "Decision Record Template",
        "decision",
        ["template", "decision"],
        "## Context\n\n_What situation required a decision?_\n\n"
        "## Decision\n\n_What was chosen?_\n\n"
        "## Options considered\n\n- **Option A:** _pros and cons_\n- **Option B:** _pros and cons_\n\n"
        "## Consequences\n\n- \n\n"
        "## Review date\n\n_When will you revisit this decision?_\n",
        True,
    ),
    "_Templates/personal-knowledge.md": (
        "Personal Knowledge Template",
        "concept",
        ["template", "pkm"],
        "## Idea in one sentence\n\n_State the durable idea clearly._\n\n"
        "## Why it matters\n\n- \n\n"
        "## Examples\n\n- \n\n"
        "## Connections\n\n_Link to people, projects, questions or other notes._\n\n"
        "## Source or origin\n\n- \n\n"
        "## My current view\n\n_What do I believe now, and what would change my mind?_\n",
        True,
    ),
}


def build() -> None:
    if VAULT_DIR.exists():
        shutil.rmtree(VAULT_DIR)
    VAULT_DIR.mkdir(parents=True)
    for category in CATEGORIES:
        (VAULT_DIR / category).mkdir()
    (VAULT_DIR / "_Templates").mkdir()

    files_manifest = []
    checksum_lines = []
    contents: dict[str, bytes] = {}
    for rel_path in sorted(FILES):
        title, kind, tags, body, is_template = FILES[rel_path]
        content = note(title, kind, tags, body, template=is_template)
        data = content.encode("utf-8")
        contents[rel_path] = data
        target = VAULT_DIR / rel_path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        sha = hashlib.sha256(data).hexdigest()
        folder = rel_path.rsplit("/", 1)[0]
        category = folder.split("/", 1)[0]
        summary = re.sub(r"^---.*?---\s*", "", content, flags=re.S).strip()
        summary = re.sub(r"^# .*?\n+", "", summary, flags=re.S)
        summary = re.sub(r"\s+", " ", summary).strip()
        if len(summary) > 260:
            summary = summary[:259].rstrip() + "…"
        files_manifest.append(
            {
                "path": rel_path,
                "folder": folder,
                "title": title,
                "category": category,
                "kind": kind,
                "bytes": len(data),
                "sha256": sha,
                "template": is_template,
                "summary": summary,
            }
        )
        checksum_lines.append(f"{sha}  {rel_path}")

    manifest = {
        "format": "secretvault-starter",
        "version": VERSION,
        "vault_id": VAULT_ID,
        "title": TITLE,
        "description": DESCRIPTION,
        "categories": CATEGORIES,
        "templates": [f["title"] for f in files_manifest if f["template"]],
        "files": files_manifest,
    }
    manifest_bytes = (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
    (VAULT_DIR / "manifest.json").write_bytes(manifest_bytes)
    manifest_sha = hashlib.sha256(manifest_bytes).hexdigest()
    checksum_lines.insert(0, f"{manifest_sha}  manifest.json")
    (VAULT_DIR / "SHA256SUMS.txt").write_bytes(("\n".join(checksum_lines) + "\n").encode("utf-8"))

    DIST_DIR.mkdir(exist_ok=True)
    zip_path = DIST_DIR / f"SecretVault-Starter-Vault-v{VERSION}.zip"
    entries = ["manifest.json", "SHA256SUMS.txt", *sorted(FILES)]
    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for rel_path in entries:
            data = (VAULT_DIR / rel_path).read_bytes()
            info = zipfile.ZipInfo(rel_path, date_time=(2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            info.create_system = 3
            zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
    print(f"Wrote {len(FILES)} notes across {len(CATEGORIES)} categories and {len(manifest['templates'])} templates")
    print(f"Starter folder: {VAULT_DIR}")
    print(f"ZIP: {zip_path} ({zip_path.stat().st_size} bytes)")
    print(f"ZIP SHA-256: {digest}")


if __name__ == "__main__":
    build()
