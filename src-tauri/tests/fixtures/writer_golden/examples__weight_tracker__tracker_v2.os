<calories/calories_template.os/tracker_v2> tracker_v2 {
    - NewEntry {
        - new_entry_header = "### New entry (golden)"
        - draft_food = "apple (golden)"
        - draft_portions = 1.5
        - draft_grams = 100.5
    }
    div standing {
        - standing_calories = 1800.5
        - standing_protein = 100.5
    }
    div limits {
        - limit_salt = 5.5
        - limit_saturated_fat = 20.5
        - limit_sugar = 50.5
        - limit_caffeine = 400.5
    }
    - History {
        - DayRecord__2 {
            - date = "2026-08-04"
            list intake {
                - {
                    - food = "coffee_latte"
                    - grams = 250
                }
                - {
                    - food = "apple"
                    - portions = 1
                }
                - {
                    - food = "apple"
                    - portions = 1
                }
                - {
                    - food = "apple"
                    - portions = 1
                }
                - {
                    - food = "apple"
                    - portions = 1
                }
                - {
                    - food = "apple"
                    - portions = 1
                }
            }
        }
        - DayRecord__3 {
            - date = "2026-08-05"
            list intake {
            }
        }
        - {
            - date = "2026-01-02"
            div targets {
                - target_calories = 0.5
                - target_protein = 0.5
            }
            list intake {
                - {
                    - food = "apple (golden)"
                    - at = "2026-01-02T12:00:00+00:00"
                    - portions = 1.5
                    - grams = 0.5
                }
                - { }
            }
        }
        - {
            - date = "2026-01-02"
            div targets {
                - target_calories = 0.5
                - target_protein = 0.5
            }

            list intake {
                - {
                    - food = "apple (golden)"
                    - at = "2026-01-02T12:00:00+00:00"
                    - portions = 1.5
                    - grams = 0.5
                }
                - { }
            }
        }
        - {
            - date = "2026-01-02"
            div targets {
                - target_calories = 0.5
                - target_protein = 0.5
            }

            list intake {
                - {
                    - food = "apple (golden)"
                    - at = "2026-01-02T12:00:00+00:00"
                    - portions = 1.5
                    - grams = 0.5
                }
                - {
                    - food = "banana (golden)"
                    - at = "2026-01-02T12:00:00+00:00"
                    - portions = 1.5
                    - grams = 0.5
                }
                - { }
            }
        }
        - {
            - date = "golden"
        }
    }
}
