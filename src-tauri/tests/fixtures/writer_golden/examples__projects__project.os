<projects/project_template.os/project> project {
    - template_version = 5
    - definition (source="project.project.os/definition", lazy=false)
    - labels_header = "### <icon=tags> Tags (golden)"
    - name = "Editor (golden)"
    - description = " (golden)"
    - Inbox {
        - {
            - added = "2001-02-03"
        }
    }
    - Items {
        - {
            - added = "2026-09-01T10:05:00+04:00"
            - handle = "parser (golden)"
            - title = "Parser mishandles nested blocks (golden)"
            - stage = ""
            - parent = ""
            - labels = ""
            - milestones = ""
            - points = 3
            - complexity = ""
            - pinned = true
            - working = true
            - worker = " (golden)"
            - worker_by = " (golden)"
            - loop = " (golden)"
            - halted = " (golden)"
            - touched_at = "2026-01-01T01:00:00+00:00"
            div Talk {
                list Comments {
                    - { }
                }
            }
            div Agents {
                list Work {
                    - { }
                }
            }
            - shape = "ticket (golden)"
        }
        - {
            - added = "2026-09-01T10:10:00+04:00"
            - handle = "brace (golden)"
            - title = "A body after a value closes the block early (golden)"
            - stage = ""
            - parent = ""
            - labels = ""
            - points = 3
            - complexity = ""
            - pinned = true
            - working = true
            - worker = " (golden)"
            - worker_by = " (golden)"
            - loop = " (golden)"
            - halted = " (golden)"
            - touched_at = "2026-01-01T01:00:00+00:00"
            div Talk {
                list Comments {
                    - { }
                }
            }
            div Agents {
                list Work {
                    - { }
                }
            }
            - shape = "ticket (golden)"
        }
        - {
            - added = "2026-09-02T11:00:00+04:00"
            - handle = "rows (golden)"
            - title = "Tighten the row layout (golden)"
            - stage = ""
            - parent = ""
            - after = ""
            - labels = ""
            - points = 5
            - complexity = ""
            - pinned = true
            - working = true
            - worker = " (golden)"
            - worker_by = " (golden)"
            - loop = " (golden)"
            - halted = " (golden)"
            - touched_at = "2026-01-01T01:00:00+00:00"
            div Talk {
                list Comments {
                    - { }
                }
            }
            div Agents {
                list Work {
                    - { }
                }
            }
            - shape = "ticket (golden)"
        }
        - {
            - added = "2026-09-02T11:30:00+04:00"
            - handle = "undo (golden)"
            - title = "Undo survives a repaint (golden)"
            - stage = ""
            - parent = ""
            - labels = ""
            - points = 6
            - complexity = ""
            - pinned = true
            - working = true
            - worker = " (golden)"
            - worker_by = " (golden)"
            - loop = " (golden)"
            - halted = " (golden)"
            - touched_at = "2026-01-01T01:00:00+00:00"
            div Talk {
                list Comments {
                    - { }
                }
            }
            div Agents {
                list Work {
                    - { }
                }
            }
            - shape = "ticket (golden)"
        }
        - {
            - added = "2026-09-03T12:00:00+04:00"
            - handle = "docs (golden)"
            - title = "Write the guide (golden)"
            - stage = ""
            - labels = ""
            - points = 3
            - complexity = ""
            - pinned = true
            - working = true
            - worker = " (golden)"
            - worker_by = " (golden)"
            - loop = " (golden)"
            - halted = " (golden)"
            - touched_at = "2026-01-01T01:00:00+00:00"
            div Talk {
                list Comments {
                    - { }
                }
            }
            div Agents {
                list Work {
                    - { }
                }
            }
            - shape = "ticket (golden)"
        }
        - {
            - added = "2026-09-04T17:00:00+04:00"
            - handle = "favicon (golden)"
            - title = "Pick a favicon (golden)"
            - stage = ""
            - after = ""
            - labels = ""
            - points = 2
            - complexity = ""
            - pinned = true
            - working = true
            - worker = " (golden)"
            - worker_by = " (golden)"
            - loop = " (golden)"
            - halted = " (golden)"
            - touched_at = "2026-01-01T01:00:00+00:00"
            div Talk {
                list Comments {
                    - { }
                }
            }
            div Agents {
                list Work {
                    - { }
                }
            }
            - shape = "ticket (golden)"
        }
        - {
            - handle = "golden"
        }
    }
    - Labels {
        - {
            - tag = "feature (golden)"
            - name = "feature (golden)"
            - color = "#0e8a16 (golden)"
            - glow = " (golden)"
            - title = " (golden)"
            div About {
                - about = " (golden)"
            }
        }
        - {
            - tag = "ui (golden)"
            - name = "interface (golden)"
            - color = "#1d76db (golden)"
            - glow = " (golden)"
            - title = " (golden)"
            div About {
                - about = " (golden)"
            }
        }
        - {
            - tag = "docs (golden)"
            - name = "docs (golden)"
            - color = "#7057ff (golden)"
            - glow = " (golden)"
            - title = " (golden)"
            div About {
                - about = " (golden)"
            }
        }
        - {
            - tag = "golden"
        }
    }
    - milestones_header = "### <icon=flag> Milestones (golden)"
    - Milestones {
        - {
            - tag = "beta (golden)"
            - name = "beta (golden)"
            - color = "#0891b2 (golden)"
            - glow = " (golden)"
            - title = " (golden)"
            div About {
                - about = " (golden)"
            }
        }
        - {
            - tag = "golden"
        }
    }
    - help = "**Items:** the open list is in the owner's order: new items go on top, and an item can be dragged to another place. A pinned item stays on top, where it cannot be dragged, and the rest are dragged among themselves below it. A heading with a sort icon sorts the list by its column while the page is open, without changing the file, pinned items still first; a sorted list cannot be dragged. A larger piece of work is the parent of smaller ones, which stand under it, indented, and fold away under its chevron; an item dragged carries its parts with it, and carried right or left as it is let go it goes under another item or out from under one; a parent reads how much of its parts is done; points say how big each is, 1 the smallest thing worth writing down and 8 most of a day; think says how much thinking building it takes, from trivial, straightforward however much of it, through low and medium to high, which wants a good understanding of several parts of the project - unassigned until it is ready; after names the items one waits on, and it is drawn grey while any of them is still open; by names whose item it is - whoever added it, and for an item an agent filed, the owner of the item it came from. for names who is to work it, usually a bot account; either can be emptied again from its picker. Only the last two comments of an item, a topic or a feature are shown at first; the show all button above them brings back the earlier ones. An item an agent loop is working on has a green border and a turning green icon by its id, and a line over it naming the account at work, as its chip, and the model it runs; other loops leave it alone. One whose loop was stopped or cut off before the work was finished has a dashed amber border and says since when: the loop still has it, and goes on with it at its next start; the Free it button under that line frees it for any loop. A request in the inbox an agent loop is filing has a green border too. A new request is held, with a dashed amber border, until its writer saves its text and presses its release button; until an agent has taken it, the same button holds it again. **Stages:** an item starts filed; planning means its plan is being worked out; ready that nothing is left to decide; testing that it is done and waits to be confirmed; parts that nothing is left on it but its parts, and once the last of them is finished or cancelled it moves to testing by itself; later that it is decided against for now. Picking finished moves it to Closed, from where it reaches the task history. Picking cancelled moves it there too, marked cancelled: it counts as neither work done nor an open part of its parent, and never reaches the task history. Neither can be picked while any part of the item is still open. A closed item is rated from 1 to 5 stars in its row: 4, which it has until another is pressed, is the ideal outcome, and 5 is for a result beyond all expectations. **Flags:** the same in every project, unlike the tags. manual marks an item for a person to work, which agents leave alone - an item added here starts with it, and taking it off hands the item to them; auto one an agent filed of its own accord; first one to take before anything else, whatever its stage; asked one whose note holds a question for the owner - once it is answered there, the flag comes off and work goes on; discuss one the owner wants an opinion on before anything is decided, which an agent gives in the note, moving the item at most to planning and flagging it asked. review one the owner wants to check: the agent loop finishes an item as soon as it reaches testing, unless it is flagged review, which leaves it at testing until a person has checked it. **Rules:** a rule is what new items are made from. It has an item's fields, and its green button spawns it: a copy goes on top of the open items with everything the rule says, all its comments too, starting at the stage the rule names. The rule then keeps only its first comment, so the first says what is to be done every time, and any after it are for the next item alone. With every set above 0 - 7 days, 1 month - an agent loop working on the project spawns the rule by itself at its first look after the next date, which can be moved by hand; each spawn, by hand too, sets it one interval on, and a rule missed for several intervals is spawned once. A rule can also be marked as needed, by its bell button or by an agent: an agent loop spawns it once no item is being worked, one item however many asked, and the mark comes off; the comments added after the first go to that item. **Milestones:** the releases or goals an item counts towards, picked from the project's list of them as tags are, and drawn leaning so they read apart from the tags beside them. **Tags and milestones** are added on this tab, each with the name its chips show, the id items carry, a colour, a line shown on hover and, under its note button, what it is about; the cross removes one, once no open item and no rule carries it. **Discussion:** anything to talk over that is neither an item nor a feature - a question, an idea not yet a plan, a note for everyone. A topic has an id, whose it is, a title and its comments; it is pinned and dropped as an item is, and its id is never one a rule has, or an item has or had, so a chip naming it is never ambiguous. **Features:** what the project could become, kept apart from the plan: each is a card with a handle in capitals, so it is never taken for an item's, a line saying what it is, its description, pros and cons, and the features it needs, excludes or goes with - those that are set stay on the card, each with its + to add more, and the link button on the card opens a picker for each that is still empty - which the area draws as lines between the cards: an arrow to a feature it needs, a red dashed line to one it excludes, a green one to one it goes with. Its standing - proposed, wanted, accepted or discarded - colours the card. Cards are placed by dragging them anywhere on the area, so features that belong together can stand together; several are moved at once by picking them with Ctrl or Shift and a click, or with a band drawn on the bare area, and dragging one of them - Escape lets go of them; a new one starts at the area's top left corner, to be dragged where it belongs. Areas, added with + area, are drawn behind the cards to show which features belong together: each has a title and a colour of its own, is dragged by its title bar and resized by its bottom right corner, and dragged with Alt or Shift held it carries the features standing in it; its body is bare area, where a band starts. Text names a feature as <$HANDLE>, which draws its chip. Text names a person as <@username>, which draws their chip, an item as <#handle> and a topic as <:handle>. **Stats:** the project added up, worked out from the lists and writing nothing: how many tasks and points there are, open and finished, and the share finished; what holds open items up - other items they wait on, a question to the owner, a check at testing; the open items by stage and by how much thinking they take; the open items by owner, and by who wrote the last comment on them, where every comment not signed by a person counts as the agents'; the closed items by status, finished or cancelled, and the finished ones by thinking, by owner and by who wrote last, counted the same way; the points finished in each of the last eight weeks, against the best of them; the points finished on each of the last year's days, the darker the more; what the agents' work on the project cost - its sessions, the dollars spent, the thousands of tokens written out, read from the cache and written to it, and the hours worked - all told and in the last thirty days, where the thirty days count the runs on open items made in them and every run on an item finished in them; the dollars a finished task the agents worked on cost on average, month by month over the last year; and how much of each tag is done, its points finished out of all its points, open and finished - an item with several tags counts in each; how far each milestone is, the same way; and the points finished by tag, where an item with several tags counts in each slice, so a slice is that tag's share of the tagged work rather than of all the points; and the dollars spent by tag, open and closed items alike, counted the same way. **Tabs:** the plan has two pages, Open, what is still to do, and Closed, what was finished or cancelled; Rules, after them, is what new items are made from; Discussion is for what is neither an item nor a feature; Features is what the project could become; Stats is the project added up; Definition is what the project is, as the document beside the tracker says it, the tags and milestones items are given, where new ones are added, and this help. A tab beside the plan is the project's own. (golden)"
    - Features {
        - {
            - added = "2026-09-02T11:05:00+04:00"
            - shape = "hex (golden)"
            - handle = "HISTORY-VIEW (golden)"
            - standing = ""
            - title = "A page that draws the edit history (golden)"
            - requires = ""
            - synergies = ""
            - touched_at = "2026-01-01T01:00:00+00:00"
            - x = 320.5
            - y = 64.5
            div Detail {
                - description = " (golden)"
                - pros_header = "**Pros** (golden)"
                - pros = " (golden)"
                - cons_header = "**Cons** (golden)"
                - cons = " (golden)"
            }
            div Talk {
                list Comments {
                    - { }
                }
            }
        }
        - {
            - added = "2026-09-02T11:10:00+04:00"
            - shape = "hex (golden)"
            - handle = "PLUGINS (golden)"
            - standing = ""
            - title = "Third-party plugins for the editor (golden)"
            - incompatible = ""
            - touched_at = "2026-01-01T01:00:00+00:00"
            - x = 40.5
            - y = 380.5
            div Detail {
                - description = " (golden)"
                - pros_header = "**Pros** (golden)"
                - pros = " (golden)"
                - cons_header = "**Cons** (golden)"
                - cons = " (golden)"
            }
            div Talk {
                list Comments {
                    - { }
                }
            }
        }
        - {
            - added = "2026-09-02T11:15:00+04:00"
            - shape = "hex (golden)"
            - handle = "SANDBOX (golden)"
            - standing = ""
            - title = "Run every document in a sandbox (golden)"
            - incompatible = ""
            - touched_at = "2026-01-01T01:00:00+00:00"
            - x = 336.5
            - y = 380.5
            div Detail {
                - description = " (golden)"
                - pros_header = "**Pros** (golden)"
                - pros = " (golden)"
                - cons_header = "**Cons** (golden)"
                - cons = " (golden)"
            }
            div Talk {
                list Comments {
                    - { }
                }
            }
        }
        - {
            - added = "2026-09-02T11:20:00+04:00"
            - shape = "hex (golden)"
            - handle = "SPELLCHECK (golden)"
            - standing = ""
            - title = "Underline misspelled words as they are typed (golden)"
            - touched_at = "2026-01-01T01:00:00+00:00"
            - x = 720.5
            - y = 24.5
            div Detail {
                - description = " (golden)"
                - pros_header = "**Pros** (golden)"
                - pros = " (golden)"
                - cons_header = "**Cons** (golden)"
                - cons = " (golden)"
            }
            div Talk {
                list Comments {
                    - { }
                }
            }
        }
        - {
            - handle = "golden"
        }
    }
    - Areas {
        - {
            - added = "2026-09-02T12:05:00+04:00"
            - title = "extending (golden)"
            - color = "#be123c (golden)"
            - x = 24.5
            - y = 336.5
            - w = 640.5
            - h = 320.5
        }
        - {
            - added = "2001-02-03"
        }
    }
    - overview_header = "### <icon=gauge> Overview (golden)"
    - open_header = "### <icon=chart-pie> Open work (golden)"
    - stages_header = "**Open items by stage** (golden)"
    - complexities_header = "**Open items by thinking** (golden)"
    - owners_header = "**Open items by owner** (golden)"
    - last_authors_header = "**Open items by who wrote last** (golden)"
    - closed_header = "### <icon=archive> Closed work (golden)"
    - statuses_header = "**Closed items by status** (golden)"
    - closed_complexities_header = "**Finished items by thinking** (golden)"
    - closed_owners_header = "**Finished items by owner** (golden)"
    - closed_last_authors_header = "**Finished items by who wrote last** (golden)"
    - pace_header = "### <icon=trending-up> Pace (golden)"
    - weeks_header = "**Points by week, against the best** (golden)"
    - activity_header = "**Points by day, the last year** (golden)"
    - work_header = "### <icon=bot> What the agents' work cost (golden)"
    - work_all_header = "**All told** (golden)"
    - work_month_header = "**The last thirty days** (golden)"
    - per_task_header = "**Each finished task, the last year** (golden)"
    - cost_per_task_header = "**$ spent** (golden)"
    - minutes_per_task_header = "**Minutes of work** (golden)"
    - comments_per_task_header = "**Characters of comments** (golden)"
    - cost_per_comment_header = "**$ per 1,000 characters of comments** (golden)"
    - tags_section_header = "### <icon=tags> Tags and milestones (golden)"
    - tags_header = "**How much of each tag is done** (golden)"
    - milestones_progress_header = "**How far each milestone is** (golden)"
    - tags_done_header = "**Points finished by tag** (golden)"
    - tags_cost_header = "**$ spent by tag** (golden)"
    - Discussion {
        - {
            - handle = "golden"
        }
    }
    - History {
        - {
            - finished_at = "2026-09-09T10:30:00+04:00"
            div Talk {
                list Comments {
                    - { }
                }
            }
            div Agents {
                list Work {
                    - { }
                }
            }
            - shape = "ticket (golden)"
            - added = "2026-09-03T12:05:00+04:00"
            - status = ""
            - title = "Document the filter (golden)"
            - handle = "gfilter (golden)"
            - parent = "docs (golden)"
            - labels = ""
            - points = 3
            - complexity = ""
            - rating = 5
            - touched_at = "2026-01-01T01:00:00+00:00"
        }
        - {
            - finished_at = "2026-09-09T12:00:00+04:00"
            - added = "2026-09-01T10:15:00+04:00"
            - status = ""
            - title = "Round-trip every real document in a test (golden)"
            - handle = "roundtrip (golden)"
            - parent = "parser (golden)"
            - labels = ""
            - milestones = ""
            - points = 7
            - complexity = ""
            - rating = 5
            - touched_at = "2026-01-01T01:00:00+00:00"
            div Talk {
                list Comments {
                    - {
                        - at = "2026-09-09T12:00:00+04:00"
                        - author = "claude-opus (medium) (golden)"
                        - status = " (golden)"
                        - body = "Built: a test per document. Two failed at first - **trailing blank lines** were dropped - and pass now. (golden)"
                    }
                    - { }
                }
            }
            div Agents {
                list Work {
                    - {
                        - at = "2026-09-09T12:00:00+04:00"
                        - kind = "build (golden)"
                        - model = "claude-opus (medium) (golden)"
                        - moved = "ready > testing (golden)"
                        - points = 7
                        - cost = 2.37
                        - read = 1421
                        - written = 97
                        - output = 32
                        - turns = 53
                        - minutes = 14.7
                        - lines = 165
                    }
                    - { }
                }
            }
            - shape = "ticket (golden)"
        }
        - {
            - finished_at = "2026-09-10T16:10:00+04:00"
            div Talk {
                list Comments {
                    - { }
                }
            }
            div Agents {
                list Work {
                    - { }
                }
            }
            - shape = "ticket (golden)"
            - added = "2026-09-03T12:10:00+04:00"
            - status = ""
            - title = "Document how a task becomes a larger one (golden)"
            - handle = "gparent (golden)"
            - parent = "docs (golden)"
            - labels = ""
            - points = 2
            - complexity = ""
            - rating = 5
            - touched_at = "2026-01-01T01:00:00+00:00"
        }
        - {
            - handle = "golden"
        }
    }
    - Rules {
        - {
            - handle = "golden"
        }
    }
}
