div exercise_tracker (border-style=none, layout="vertical", mutable=true) {
    text header = "## Exercise Tracker (golden)"
    div (hidden=true) {
        div ExerciseRecord (margin=0, padding=0) {
            string eid (hidden=true, margin=0) = ""
            string description (margin=0, width=20%) = $(/exercise_tracker/Exercises.find(eid)/description)
            int sets (margin=0, width=5%) = 3
            int reps (margin=0, width=5%) = 20
            float weight (margin=0, precision=1, suffix=" kg", width=5%) = 9.6
            float volume (margin=0, precision=1, suffix=" kg", width=5%) = $(reps*weight)
            timestamp time (margin=0, width=10%) = "2025-08-10T12:48:13.509010+00:00"
            button rem (icon="cross", margin=0, width=2%) {
                on click {
                    remove (list="/exercise_tracker/History", key-field="time", key-value=$(../time))
                }
            }
        }
        <ExerciseRecord> ExerciseRecordSample {
            - eid = "bench_press_db"
            - sets = 1
            - reps = 18
            - weight = 16.1
            - time = "2026-08-09T07:30:00+00:00"
        }
    }
    div (hidden=true) {
        div Exercise (alignment="center", background-color=$(
                days_since(last_done) >= 5 ? "#4b0a0aff" : 
                (days_since(last_done) >= 3 ? "#654d04ff" : 
                (days_since(last_done) >= 1 ? "inherit" : "#1c4005ff"))), layout="horizontal", margin=0) {
            string id (hidden=true) = ""
            string description (margin=0, width=30%) = ""
            div plates (layout="horizontal", margin=0) {
                int p1 = 0
                int p2 = 1
                int p3 = 0
                int p4 = 0
            }
            float weight (fallback=$(1.1+plates/p1*1.0 + plates/p2*2.5 + plates/p3*5.0 + plates/p4*15.0), label="Weight", margin=0) = null
            int sets (label="Sets", margin=0) = 3
            int reps (label="Reps", margin=0) = 10
            timestamp last_done (label="Last Done", margin=0, format="elapsed", width=200px) = $(/exercise_tracker/History.filter(|x| x/eid == ../id).map(|x| x/time).max())
            button done (label="Done", margin=0) {
                on click {
                    append (list="/exercise_tracker/History") {
                        - eid = $(../id)
                        - sets = $(../sets)
                        - reps = $(../reps)
                        - weight = $(../weight)
                        - time = $(now())
                    }
                }
            }
        }
    }
    div (border-style=none) {
        list Exercises (border-style=none, entry=<Exercise>, key="id", layout="vertical", sort-by=$(|x| x/last_done), width=50%) {
            - {
                - id = "deltoids_lateral_raise (golden)"
                - description = "Deltoids: Lateral raise (golden)"
                div plates {
                    int p1 = 2
                    int p2 = 2
                    int p3 = 2
                    int p4 = 1
                }
                - weight = 0.5
                - sets = 4
                - reps = 27
            }
            - {
                - id = "deltoids_shoulder_press (golden)"
                - description = "Deltoids: Shoulder Press (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 1
                    int p4 = 2
                }
                - weight = 0.5
                - sets = 4
                - reps = 17
            }
            - {
                - id = "deltoids_reverse_fly (golden)"
                - description = "Deltoids: Reverse Fly (golden)"
                div plates {
                    int p1 = 2
                    int p2 = 2
                    int p3 = 2
                    int p4 = 1
                }
                - weight = 0.5
                - sets = 3
                - reps = 22
            }
            - {
                - id = "triceps_overhead_extension (golden)"
                - description = "Triceps: Overhead Extension (golden)"
                div plates {
                    int p1 = 2
                    int p2 = 2
                    int p3 = 2
                    int p4 = 1
                }
                - weight = 0.5
                - sets = 4
                - reps = 21
            }
            - {
                - id = "bench_press_db (golden)"
                - description = "Bench Press DB (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 1
                    int p4 = 2
                }
                - weight = 0.5
                - sets = 2
                - reps = 19
            }
            - {
                - id = "rhomboid_2_hand_rows (golden)"
                - description = "Rhomboid: 2-Hand Rows (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 1
                    int p4 = 2
                }
                - weight = 0.5
                - sets = 4
                - reps = 26
            }
            - {
                - id = "rhomboid_1_hand_rows (golden)"
                - description = "Rhomboid: 1-Hand Rows (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 2
                    int p4 = 2
                }
                - weight = 0.5
                - sets = 4
                - reps = 22
            }
            - {
                - id = "push_ups (golden)"
                - description = "Push Ups (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 1
                    int p4 = 1
                }
                - weight = 35.5
                - sets = 2
                - reps = 18
            }
            - {
                - id = "pelvic_stretch (golden)"
                - description = "Pelvic Stretch (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 2
                    int p4 = 2
                }
                - weight = 0.5
                - sets = 2
                - reps = 34
            }
            - {
                - id = "sit_ups (golden)"
                - description = "Sit Ups (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 1
                    int p4 = 1
                }
                - weight = 15.5
                - sets = 2
                - reps = 36
            }
            - {
                - id = "traps_shrugs (golden)"
                - description = "Traps: Shrugs (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 2
                    int p4 = 2
                }
                - weight = 0.5
                - sets = 2
                - reps = 23
            }
            - {
                - id = "hammer_curls (golden)"
                - description = "Hammer Curls (golden)"
                div plates {
                    int p1 = 1
                    int p2 = 1
                    int p3 = 1
                    int p4 = 2
                }
                - weight = 0.5
                - sets = 2
                - reps = 17
            }
            - {
                - id = "golden"
            }
        }
        div plots (height=800px, width=40%) {
            chart C (height=100%, width=100%) {
                plot P1 (color="#b42c22ff", label="Bicep Curls", source=$( /exercise_tracker/History.filter(|x| x/eid == "bicep_curls") ), x=$(|x| x/time), y=$(|x| x/volume))
                plot P9 (color="#cc4f6aff", label="Hammer Curls", source=$( /exercise_tracker/History.filter(|x| x/eid == "hammer_curls") ), x=$(|x| x/time), y=$(|x| x/volume))
                plot P2 (color=#4A90E2, label="Triceps", source=$( /exercise_tracker/History.filter(|x| x/eid == "triceps_overhead_extension") ), x=$(|x| x/time), y=$(|x| x/volume))
                plot P3 (color="#599b1fff", label="Deltoids Lateral", source=$( /exercise_tracker/History.filter(|x| x/eid == "deltoids_lateral_raise") ), x=$(|x| x/time), y=$(|x| x/volume))
                plot P4 (color="#649317ff", label="Deltoids Shoulder Press", source=$( /exercise_tracker/History.filter(|x| x/eid == "deltoids_shoulder_press") ), x=$(|x| x/time), y=$(|x| x/volume))
                plot P5 (color="#569b3fff", label="Deltoids Reverse Fly", source=$( /exercise_tracker/History.filter(|x| x/eid == "deltoids_reverse_fly") ), x=$(|x| x/time), y=$(|x| x/volume))
                plot P6 (color="#9c33caff", label="Rhomboid 1-Hand", source=$( /exercise_tracker/History.filter(|x| x/eid == "rhomboid_1_hand_rows") ), x=$(|x| x/time), y=$(|x| x/volume))
                plot P7 (color="#ab59ceff", label="Rhomboid 2-Hand", source=$( /exercise_tracker/History.filter(|x| x/eid == "rhomboid_2_hand_rows") ), x=$(|x| x/time), y=$(|x| x/volume))
                plot P8 (color="#c9b941ff", label="Bench Press", source=$( /exercise_tracker/History.filter(|x| x/eid == "bench_press_db") ), x=$(|x| x/time), y=$(|x| x/volume))
            }
        }
    }
    list History (entry=<ExerciseRecord>, layout="vertical", margin=0, spacing=0) {
        - {
            - eid = "deltoids_lateral_raise (golden)"
            - sets = 4
            - reps = 21
            - weight = 10.1
            - time = "2026-08-01T17:12:00+00:00"
        }
        - {
            - eid = "rhomboid_1_hand_rows (golden)"
            - sets = 4
            - reps = 13
            - weight = 16.6
            - time = "2026-08-01T14:24:00+00:00"
        }
        - {
            - eid = "push_ups (golden)"
            - sets = 4
            - reps = 21
            - weight = 0.5
            - time = "2026-08-01T11:36:00+00:00"
        }
        - {
            - eid = "pelvic_stretch (golden)"
            - sets = 2
            - reps = 31
            - weight = 0.5
            - time = "2026-08-01T08:48:00+00:00"
        }
        - {
            - eid = "triceps_overhead_extension (golden)"
            - sets = 4
            - reps = 17
            - weight = 10.1
            - time = "2026-08-02T14:08:00+00:00"
        }
        - {
            - eid = "deltoids_reverse_fly (golden)"
            - sets = 4
            - reps = 16
            - weight = 6.6
            - time = "2026-08-02T11:20:00+00:00"
        }
        - {
            - eid = "bench_press_db (golden)"
            - sets = 4
            - reps = 11
            - weight = 16.6
            - time = "2026-08-02T08:32:00+00:00"
        }
        - {
            - eid = "traps_shrugs (golden)"
            - sets = 4
            - reps = 16
            - weight = 16.6
            - time = "2026-08-02T17:44:00+00:00"
        }
        - {
            - eid = "hammer_curls (golden)"
            - sets = 4
            - reps = 13
            - weight = 16.6
            - time = "2026-08-03T11:04:00+00:00"
        }
        - {
            - eid = "deltoids_shoulder_press (golden)"
            - sets = 4
            - reps = 11
            - weight = 16.6
            - time = "2026-08-03T08:16:00+00:00"
        }
        - {
            - eid = "rhomboid_2_hand_rows (golden)"
            - sets = 4
            - reps = 13
            - weight = 11.6
            - time = "2026-08-03T17:28:00+00:00"
        }
        - {
            - eid = "sit_ups (golden)"
            - sets = 4
            - reps = 26
            - weight = 0.5
            - time = "2026-08-03T14:40:00+00:00"
        }
        - {
            - eid = "bicep_curls (golden)"
            - sets = 4
            - reps = 14
            - weight = 16.6
            - time = "2026-08-04T08:00:00+00:00"
        }
        - {
            - eid = "deltoids_lateral_raise (golden)"
            - sets = 4
            - reps = 22
            - weight = 10.1
            - time = "2026-08-04T17:12:00+00:00"
        }
        - {
            - eid = "rhomboid_1_hand_rows (golden)"
            - sets = 4
            - reps = 14
            - weight = 16.6
            - time = "2026-08-04T14:24:00+00:00"
        }
        - {
            - eid = "push_ups (golden)"
            - sets = 4
            - reps = 22
            - weight = 0.5
            - time = "2026-08-04T11:36:00+00:00"
        }
        - {
            - eid = "pelvic_stretch (golden)"
            - sets = 2
            - reps = 32
            - weight = 0.5
            - time = "2026-08-04T08:48:00+00:00"
        }
        - {
            - eid = "triceps_overhead_extension (golden)"
            - sets = 4
            - reps = 18
            - weight = 10.1
            - time = "2026-08-05T14:08:00+00:00"
        }
        - {
            - eid = "deltoids_reverse_fly (golden)"
            - sets = 4
            - reps = 17
            - weight = 6.6
            - time = "2026-08-05T11:20:00+00:00"
        }
        - {
            - eid = "bench_press_db (golden)"
            - sets = 4
            - reps = 12
            - weight = 16.6
            - time = "2026-08-05T08:32:00+00:00"
        }
        - {
            - eid = "traps_shrugs (golden)"
            - sets = 4
            - reps = 17
            - weight = 16.6
            - time = "2026-08-05T17:44:00+00:00"
        }
        - {
            - eid = "hammer_curls (golden)"
            - sets = 4
            - reps = 14
            - weight = 16.6
            - time = "2026-08-06T11:04:00+00:00"
        }
        - {
            - eid = "deltoids_shoulder_press (golden)"
            - sets = 4
            - reps = 12
            - weight = 16.6
            - time = "2026-08-06T08:16:00+00:00"
        }
        - {
            - eid = "rhomboid_2_hand_rows (golden)"
            - sets = 4
            - reps = 14
            - weight = 11.6
            - time = "2026-08-06T17:28:00+00:00"
        }
        - {
            - eid = "sit_ups (golden)"
            - sets = 4
            - reps = 27
            - weight = 0.5
            - time = "2026-08-06T14:40:00+00:00"
        }
        - {
            - eid = "bicep_curls (golden)"
            - sets = 4
            - reps = 15
            - weight = 16.6
            - time = "2026-08-07T08:00:00+00:00"
        }
        - {
            - eid = "deltoids_lateral_raise (golden)"
            - sets = 4
            - reps = 23
            - weight = 10.1
            - time = "2026-08-07T17:12:00+00:00"
        }
        - {
            - eid = "rhomboid_1_hand_rows (golden)"
            - sets = 4
            - reps = 15
            - weight = 16.6
            - time = "2026-08-07T14:24:00+00:00"
        }
        - {
            - eid = "push_ups (golden)"
            - sets = 4
            - reps = 23
            - weight = 0.5
            - time = "2026-08-07T11:36:00+00:00"
        }
        - {
            - eid = "pelvic_stretch (golden)"
            - sets = 2
            - reps = 33
            - weight = 0.5
            - time = "2026-08-07T08:48:00+00:00"
        }
        - {
            - eid = "triceps_overhead_extension (golden)"
            - sets = 4
            - reps = 19
            - weight = 10.1
            - time = "2026-08-08T14:08:00+00:00"
        }
        - {
            - eid = "deltoids_reverse_fly (golden)"
            - sets = 4
            - reps = 18
            - weight = 6.6
            - time = "2026-08-08T11:20:00+00:00"
        }
        - {
            - eid = "bench_press_db (golden)"
            - sets = 4
            - reps = 13
            - weight = 16.6
            - time = "2026-08-08T08:32:00+00:00"
        }
        - {
            - eid = "traps_shrugs (golden)"
            - sets = 4
            - reps = 18
            - weight = 16.6
            - time = "2026-08-08T17:44:00+00:00"
        }
        - {
            - eid = "hammer_curls (golden)"
            - sets = 4
            - reps = 15
            - weight = 16.6
            - time = "2026-08-09T11:04:00+00:00"
        }
        - {
            - eid = "deltoids_shoulder_press (golden)"
            - sets = 4
            - reps = 13
            - weight = 16.6
            - time = "2026-08-09T08:16:00+00:00"
        }
        - {
            - eid = "rhomboid_2_hand_rows (golden)"
            - sets = 4
            - reps = 15
            - weight = 11.6
            - time = "2026-08-09T17:28:00+00:00"
        }
        - {
            - eid = "sit_ups (golden)"
            - sets = 4
            - reps = 28
            - weight = 0.5
            - time = "2026-08-09T14:40:00+00:00"
        }
        - {
            - eid = "bicep_curls (golden)"
            - sets = 4
            - reps = 16
            - weight = 16.6
            - time = "2026-08-10T08:00:00+00:00"
        }
        - {
            - eid = "deltoids_lateral_raise (golden)"
            - sets = 4
            - reps = 24
            - weight = 10.1
            - time = "2026-08-10T17:12:00+00:00"
        }
        - {
            - eid = "rhomboid_1_hand_rows (golden)"
            - sets = 4
            - reps = 16
            - weight = 16.6
            - time = "2026-08-10T14:24:00+00:00"
        }
        - {
            - eid = "push_ups (golden)"
            - sets = 4
            - reps = 24
            - weight = 0.5
            - time = "2026-08-10T11:36:00+00:00"
        }
        - {
            - eid = "pelvic_stretch (golden)"
            - sets = 2
            - reps = 34
            - weight = 0.5
            - time = "2026-08-10T08:48:00+00:00"
        }
        - {
            - eid = "triceps_overhead_extension (golden)"
            - sets = 4
            - reps = 20
            - weight = 10.1
            - time = "2026-08-11T14:08:00+00:00"
        }
        - {
            - eid = "deltoids_reverse_fly (golden)"
            - sets = 4
            - reps = 19
            - weight = 6.6
            - time = "2026-08-11T11:20:00+00:00"
        }
        - {
            - eid = "bench_press_db (golden)"
            - sets = 4
            - reps = 14
            - weight = 16.6
            - time = "2026-08-11T08:32:00+00:00"
        }
        - {
            - eid = "traps_shrugs (golden)"
            - sets = 4
            - reps = 19
            - weight = 16.6
            - time = "2026-08-11T17:44:00+00:00"
        }
        - {
            - eid = "hammer_curls (golden)"
            - sets = 4
            - reps = 16
            - weight = 16.6
            - time = "2026-08-12T11:04:00+00:00"
        }
        - {
            - eid = "deltoids_shoulder_press (golden)"
            - sets = 4
            - reps = 14
            - weight = 16.6
            - time = "2026-08-12T08:16:00+00:00"
        }
        - {
            - eid = "rhomboid_2_hand_rows (golden)"
            - sets = 4
            - reps = 16
            - weight = 11.6
            - time = "2026-08-12T17:28:00+00:00"
        }
        - {
            - eid = "sit_ups (golden)"
            - sets = 4
            - reps = 29
            - weight = 0.5
            - time = "2026-08-12T14:40:00+00:00"
        }
        - {
            - eid = "bicep_curls (golden)"
            - sets = 4
            - reps = 17
            - weight = 16.6
            - time = "2026-08-13T08:00:00+00:00"
        }
        - {
            - eid = "deltoids_lateral_raise (golden)"
            - sets = 4
            - reps = 25
            - weight = 10.1
            - time = "2026-08-13T17:12:00+00:00"
        }
        - {
            - eid = "rhomboid_1_hand_rows (golden)"
            - sets = 4
            - reps = 17
            - weight = 16.6
            - time = "2026-08-13T14:24:00+00:00"
        }
        - {
            - eid = "push_ups (golden)"
            - sets = 4
            - reps = 25
            - weight = 0.5
            - time = "2026-08-13T11:36:00+00:00"
        }
        - {
            - eid = "pelvic_stretch (golden)"
            - sets = 2
            - reps = 35
            - weight = 0.5
            - time = "2026-08-13T08:48:00+00:00"
        }
        - {
            - eid = "triceps_overhead_extension (golden)"
            - sets = 4
            - reps = 21
            - weight = 10.1
            - time = "2026-08-14T14:08:00+00:00"
        }
        - {
            - eid = "deltoids_reverse_fly (golden)"
            - sets = 4
            - reps = 20
            - weight = 6.6
            - time = "2026-08-14T11:20:00+00:00"
        }
        - {
            - eid = "bench_press_db (golden)"
            - sets = 4
            - reps = 15
            - weight = 16.6
            - time = "2026-08-14T08:32:00+00:00"
        }
        - {
            - eid = "traps_shrugs (golden)"
            - sets = 4
            - reps = 20
            - weight = 16.6
            - time = "2026-08-14T17:44:00+00:00"
        }
        - { }
    }
}
