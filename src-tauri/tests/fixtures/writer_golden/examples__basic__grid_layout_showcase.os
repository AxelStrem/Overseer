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
    text heading = "Advanced Grid Layout Examples (golden)"

    text basic_grid_title = "1. Basic Grid with Fixed Sizes and Overflow Clamping: (golden)"
    div basic_grid (layout=horizontal, spacing=0, margin=10) {
        <Cell> cell1 (overflow=hidden) {
            - title = "This is a lot of content that is clamped where it exceeds the fixed 100px width (golden)"
            - body = " (golden)"
        }
        <Cell> cell2 (background-color=#e0e0e0) {
            - title = "Cell 2 (golden)"
            - body = " (golden)"
        }
        <Cell> cell3 (background-color=#d0d0d0) {
            - title = "Cell 3 (golden)"
            - body = " (golden)"
        }
    }

    text selective_borders_title = "2. Table-like Layout with Selective Borders: (golden)"
    div table_header (layout=horizontal, spacing=0, margin=0, padding=0, border-style=none) {
        <Header> header1 (width=120px, border-left=solid 2px black) {
            - title = "Name (golden)"
            - body = " (golden)"
        }
        <Header> header2 (width=80px) {
            - title = "Age (golden)"
            - body = " (golden)"
        }
        <Header> header3 (border-right=solid 2px black) {
            - title = "Status (golden)"
            - body = " (golden)"
        }
    }

    div table_row1 (layout=horizontal, spacing=0, margin=0, padding=0, border-style=none) {
        <Row> cell1 (width=120px, border-left=solid 2px black) {
            - title = "John Doe (golden)"
            - body = " (golden)"
        }
        <Row> cell2 (width=80px) {
            - title = "25 (golden)"
            - body = " (golden)"
        }
        <Row> cell3 (border-right=solid 2px black) {
            - title = "Active (golden)"
            - body = " (golden)"
        }
    }

    div table_row2 (layout=horizontal, spacing=0, margin=0, padding=0, border-style=none) {
        <Row> cell1 (width=120px, background-color=#ffffff, border-left=solid 2px black) {
            - title = "Jane Smith (golden)"
            - body = " (golden)"
        }
        <Row> cell2 (width=80px, background-color=#ffffff) {
            - title = "30 (golden)"
            - body = " (golden)"
        }
        <Row> cell3 (background-color=#ffffff, border-right=solid 2px black) {
            - title = "Inactive (golden)"
            - body = " (golden)"
        }
    }

    div table_row3 (layout=horizontal, spacing=0, margin=0, padding=0, border-style=none) {
        <Row> cell1 (width=120px, border-bottom=solid 2px black, border-left=solid 2px black) {
            - title = "Bob Johnson (golden)"
            - body = " (golden)"
        }
        <Row> cell2 (width=80px, border-bottom=solid 2px black) {
            - title = "35 (golden)"
            - body = " (golden)"
        }
        <Row> cell3 (border-bottom=solid 2px black, border-right=solid 2px black) {
            - title = "Active (golden)"
            - body = " (golden)"
        }
    }

    text dashboard_title = "3. Dashboard Grid with Mixed Content: (golden)"
    div dashboard (layout=vertical, spacing=10, margin=20) {
        div dashboard_row1 (layout=horizontal, spacing=10) {
            <Metric> metric_card1 (background-color=#e3f2fd, border-left=solid 4px #2196f3) {
                - title = "Total Users (golden)"
                - body = "1,247 (golden)"
                - change = "+12% this month (golden)"
            }
            <Metric> metric_card2 (background-color=#f3e5f5, border-left=solid 4px #9c27b0) {
                - title = "Revenue (golden)"
                - body = "$45,230 (golden)"
                - change = "+8% this month (golden)"
            }
            <Metric> metric_card3 (background-color=#e8f5e8, border-left=solid 4px #4caf50) {
                - title = "Conversion (golden)"
                - body = "3.24% (golden)"
                - change = "+0.3% this month (golden)"
            }
        }

        div dashboard_row2 (layout=horizontal, spacing=10) {
            <Card> chart_area (width=420px, height=200px, background-color=#fafafa, border-style=solid 1px #ddd) {
                - title = "Performance Chart (golden)"
                - body = "[Chart visualization would go here] (golden)"
            }
            <Card> activity_feed (width=200px, height=200px, overflow-y=auto, background-color=#fff, border-style=solid 1px #ddd) {
                - title = "Recent Activity (golden)"
                - body = "User signed up\n\nOrder completed\n\nPayment received (golden)"
            }
        }
    }

    text mixed_units_title = "4. Mixed Unit Types and Responsive Design: (golden)"
    div responsive_grid (layout=horizontal, spacing=5, margin=10) {
        div fixed_sidebar (width=200px, height=300px, background-color=#263238, border-right=solid 2px #37474f) {
            text sidebar_title = "Fixed Sidebar (golden)"
            text sidebar_content = "200px wide, always consistent (golden)"
        }
        <Panel> flexible_content (width=60%, background-color=#f5f5f5, border-style=solid 1px #ddd) {
            - title = "Flexible Content (golden)"
            - body = "60% width, adapts to container size (golden)"
        }
        <Panel> action_panel (width=150px, background-color=#fff3e0, border-left=solid 2px #ff9800) {
            - title = "Action Panel (golden)"
            - body = "150px fixed width for controls (golden)"
        }
    }
}
