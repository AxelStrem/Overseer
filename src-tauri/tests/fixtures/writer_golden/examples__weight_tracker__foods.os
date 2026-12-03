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
            - handle = "chicken_wrap (golden)"
            - name = "Chicken Wrap (golden)"
            - sub_name = " (golden)"
            - portion_weight = 300.5
            - labels = ""
            div per_100g {
                - calories = 137.5
                - protein = 9.5
                - fat = 8.2
                - saturated_fat = 1.5
                - trans_fat = 0.5
                - carbs = 6.8
                - sugar = 1.8
                - sugar_added = 0.5
                - fibre = 2.2
                - salt = 0.61
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "coffee_latte (golden)"
            - name = "Coffee Latte (golden)"
            - sub_name = " (golden)"
            - portion_weight = 250.5
            - labels = ""
            div per_100g {
                - calories = 80.5
                - protein = 0.5
                - fat = 10.5
                - saturated_fat = 2.5
                - trans_fat = 0.5
                - carbs = 20.5
                - sugar = 5.5
                - sugar_added = 0.5
                - fibre = 0.5
                - salt = 0.5
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 33.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "pizza_slice (golden)"
            - name = "Pizza Slice (golden)"
            - sub_name = " (golden)"
            - portion_weight = 125.5
            div per_100g {
                - calories = 340.5
                - protein = 3.5
                - fat = 12.5
                - saturated_fat = 4.5
                - trans_fat = 0.5
                - carbs = 62.5
                - sugar = 3.5
                - sugar_added = 0.5
                - fibre = 3.5
                - salt = 1.5
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "potato_salad (golden)"
            - name = "Potato Salad (golden)"
            - sub_name = " (golden)"
            - portion_weight = 200.5
            div per_100g {
                - calories = 150.5
                - protein = 5.5
                - fat = 5.5
                - saturated_fat = 1.5
                - trans_fat = 0.5
                - carbs = 5.5
                - sugar = 1.5
                - sugar_added = 0.5
                - fibre = 10.5
                - salt = 1.5
                - vitamin_d = 0.6
                - calcium = 25.5
                - iron = 1.3
                - potassium = 180.5
                - caffeine = 0.5
                - alcohol = 0.5
            }
        }
        - {
            - handle = "banana (golden)"
            - name = "Banana (golden)"
            - sub_name = " (golden)"
            - portion_weight = 118.5
            - labels = ""

            // Per 100 g - the canonical side. Defaults live here.
            div per_100g {
                - calories = 89.5
                - protein = 1.6
                - fat = 0.5
                - saturated_fat = 1.5
                - trans_fat = 0.5
                - carbs = 23.4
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
        - {
            - handle = "golden"
        }
    }
}
