<calories/foods_template.os/food_catalog> food_catalog {
    - Catalog {
        - {
            - handle = "apple"
            - name = "Apple"
            - portion_weight = 180
            - labels = "vegetarian, vegan"
            div per_100g {
                - calories = 52
                - protein = 0.3
                - fat = 0.2
                - saturated_fat = 0.1
                - carbs = 14
                - sugar = 10.4
                - fibre = 2.4
                - salt = 0
            }
        }
        - {
            - handle = "chicken_wrap"
            - name = "Chicken Wrap"
            - portion_weight = 300
            - labels = "meat"
            div per_100g {
                - calories = 137
                - protein = 9
                - fat = 7.7
                - saturated_fat = 1
                - carbs = 6.3
                - sugar = 1.3
                - fibre = 1.7
                - salt = 0.11
            }
        }
        - {
            - handle = "coffee_latte"
            - name = "Coffee Latte"
            - portion_weight = 250
            - labels = "vegetarian, dairy, caffeine"
            div per_100g {
                - calories = 80
                - protein = 0
                - fat = 10
                - saturated_fat = 2
                - carbs = 20
                - sugar = 5
                - fibre = 0
                - salt = 0
                - caffeine = 33
            }
        }
        - {
            - handle = "pizza_slice"
            - name = "Pizza Slice"
            - portion_weight = 125
            div per_100g {
                - calories = 340
                - protein = 3
                - fat = 12
                - saturated_fat = 4
                - carbs = 62
                - sugar = 3
                - fibre = 3
                - salt = 1
            }
        }
        - {
            - handle = "potato_salad"
            - name = "Potato Salad"
            - portion_weight = 200
            div per_100g {
                - calories = 150
                - protein = 5
                - fat = 5
                - saturated_fat = 1
                - carbs = 5
                - sugar = 1
                - fibre = 10
                - salt = 1
            }
        }
        - {
            - handle = "banana"
            - name = "Banana"
            - portion_weight = 118
            - labels = "vegetarian, vegan"

            // Per 100 g - the canonical side. Defaults live here.
            div per_100g {
                - calories = 89
                - protein = 1.1
                - fat = 0
                - carbs = 22.9
            }
        }
    }
}
