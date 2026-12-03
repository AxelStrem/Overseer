<calories/foods_template.os/food_catalog> food_catalog {
    - header = "# Food Catalog (golden)"
    div NewFood {
        - new_header = "### Add a food (golden)"
        - draft {
            - handle = "new_food (golden)"
            - name = "New Food (golden)"
            - sub_name = " (golden)"
            - portion_weight = 100.5
            div per_100g {
                - calories = 100.5
                - protein = 5.5
                - fat = 5.5
                - saturated_fat = 1.5
                - trans_fat = 0.5
                - carbs = 10.5
                - sugar = 2.5
                - sugar_added = 0.5
                - fibre = 1.5
                - salt = 0.7
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
    }
    - labels_header = "## Tags (golden)"
    - Labels {
        - {
            - tag = "golden"
        }
    }
    - Catalog {
        - {
            - handle = "golden"
        }
    }
}
