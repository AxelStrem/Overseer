div (hidden=true) {
    div Card (padding=8, spacing=8, layout=vertical) {
        context theme {
            - text = "#1e293b"
        }
        text title (padding=0, margin=0, value-padding="0 2px") = ""
        text body (padding=0, margin=0, value-padding="0 2px") = ""
    }
    <Card> Cell (width=100px, height=60px, padding=4, spacing=0, margin=0, background-color=#f0f0f0, border-style=solid 1px black) {
        - body (hidden=true)
    }
    <Cell> Row (height=35px, background-color=#f9f9f9, border-style=none, border-bottom=solid 1px #ccc, border-radius=0px) { }
    <Row> Header (height=40px, background-color=#333, border-bottom=solid 2px black, border-top=solid 2px black) {
        context theme {
            - text = "white"
        }
    }
    <Card> Metric (width=200px, height=120px, border-style=default) {
        - body (font-size=22px, font-weight=bold)
        +text change (padding=0, margin=0, value-padding="0 2px", font-size=12px) = ""
    }
    <Card> Panel (height=300px, overflow-y=auto) { }
}

tab grid_examples {
    text heading = "Advanced Grid Layout Examples"

    text basic_grid_title = "1. Basic Grid with Fixed Sizes and Overflow Clamping:"
    div basic_grid (layout=horizontal, spacing=0, margin=10) {
        <Cell> cell1 (overflow=hidden) {
            - title = "This is a lot of content that is clamped where it exceeds the fixed 100px width"
        }
        <Cell> cell2 (background-color=#e0e0e0) {
            - title = "Cell 2"
        }
        <Cell> cell3 (background-color=#d0d0d0) {
            - title = "Cell 3"
        }
    }

    text selective_borders_title = "2. Table-like Layout with Selective Borders:"
    div table_header (layout=horizontal, spacing=0, margin=0, padding=0, border-style=none) {
        <Header> header1 (width=120px, border-left=solid 2px black) {
            - title = "Name"
        }
        <Header> header2 (width=80px) {
            - title = "Age"
        }
        <Header> header3 (border-right=solid 2px black) {
            - title = "Status"
        }
    }

    div table_row1 (layout=horizontal, spacing=0, margin=0, padding=0, border-style=none) {
        <Row> cell1 (width=120px, border-left=solid 2px black) {
            - title = "John Doe"
        }
        <Row> cell2 (width=80px) {
            - title = "25"
        }
        <Row> cell3 (border-right=solid 2px black) {
            - title = "Active"
        }
    }

    div table_row2 (layout=horizontal, spacing=0, margin=0, padding=0, border-style=none) {
        <Row> cell1 (width=120px, background-color=#ffffff, border-left=solid 2px black) {
            - title = "Jane Smith"
        }
        <Row> cell2 (width=80px, background-color=#ffffff) {
            - title = "30"
        }
        <Row> cell3 (background-color=#ffffff, border-right=solid 2px black) {
            - title = "Inactive"
        }
    }

    div table_row3 (layout=horizontal, spacing=0, margin=0, padding=0, border-style=none) {
        <Row> cell1 (width=120px, border-bottom=solid 2px black, border-left=solid 2px black) {
            - title = "Bob Johnson"
        }
        <Row> cell2 (width=80px, border-bottom=solid 2px black) {
            - title = "35"
        }
        <Row> cell3 (border-bottom=solid 2px black, border-right=solid 2px black) {
            - title = "Active"
        }
    }

    text dashboard_title = "3. Dashboard Grid with Mixed Content:"
    div dashboard (layout=vertical, spacing=10, margin=20) {
        div dashboard_row1 (layout=horizontal, spacing=10) {
            <Metric> metric_card1 (background-color=#e3f2fd, border-left=solid 4px #2196f3) {
                - title = "Total Users"
                - body = "1,247"
                - change = "+12% this month"
            }
            <Metric> metric_card2 (background-color=#f3e5f5, border-left=solid 4px #9c27b0) {
                - title = "Revenue"
                - body = "$45,230"
                - change = "+8% this month"
            }
            <Metric> metric_card3 (background-color=#e8f5e8, border-left=solid 4px #4caf50) {
                - title = "Conversion"
                - body = "3.24%"
                - change = "+0.3% this month"
            }
        }

        div dashboard_row2 (layout=horizontal, spacing=10) {
            <Card> chart_area (width=420px, height=200px, background-color=#fafafa, border-style=solid 1px #ddd) {
                - title = "Performance Chart"
                - body = "[Chart visualization would go here]"
            }
            <Card> activity_feed (width=200px, height=200px, overflow-y=auto, background-color=#fff, border-style=solid 1px #ddd) {
                - title = "Recent Activity"
                - body = "User signed up\n\nOrder completed\n\nPayment received"
            }
        }
    }

    text mixed_units_title = "4. Mixed Unit Types and Responsive Design:"
    div responsive_grid (layout=horizontal, spacing=5, margin=10) {
        div fixed_sidebar (width=200px, height=300px, background-color=#263238, border-right=solid 2px #37474f) {
            text sidebar_title = "Fixed Sidebar"
            text sidebar_content = "200px wide, always consistent"
        }
        <Panel> flexible_content (width=60%, background-color=#f5f5f5, border-style=solid 1px #ddd) {
            - title = "Flexible Content"
            - body = "60% width, adapts to container size"
        }
        <Panel> action_panel (width=150px, background-color=#fff3e0, border-left=solid 2px #ff9800) {
            - title = "Action Panel"
            - body = "150px fixed width for controls"
        }
    }
}
