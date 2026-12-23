// Chart.js with what this page's charts use of it, a part of the page of its own: charts.js
// fetches it when a document first draws a chart.
import {
    Chart, CategoryScale, LinearScale, PointElement, LineElement, LineController, ArcElement,
    PieController, DoughnutController, BarElement, BarController, Title, Tooltip, Legend, Interaction
} from 'chart.js'

// Register Chart.js components
Chart.register(
    CategoryScale,
    LinearScale,
    PointElement,
    LineElement,
    LineController,
    // A chart that says `kind="pie"` draws slices instead of a line. Chart.js only knows the
    // controllers that are registered, and an unregistered one fails at draw time rather than
    // at configuration - so these belong here even though most charts are lines.
    ArcElement,
    PieController,
    DoughnutController,
    // A chart that says `kind="bar"` draws its figures against a limit each - see
    // `barChartConfig`. Same reason these are listed: unregistered fails at draw time.
    BarElement,
    BarController,
    Title,
    Tooltip,
    Legend
);

// How far past a plot's first or last point, in pixels, the cursor still finds that point.
const SLICE_REACH = 8

// What hovering a line chart finds by default: each shown plot's point nearest the cursor's x.
// Chart.js's own `index` mode takes the point at the same place in every plot's data, which is
// the same x only when every plot has a point at every x; ours each have their own. A plot whose
// points do not reach the cursor is left out, and so is a line fitted to a trend, which has no
// points of its own to say anything about.
Interaction.modes.slice = function (chart, e, _options, useFinalPosition) {
    const items = []
    for (const meta of chart.getSortedVisibleDatasetMetas()) {
        if (chart.data.datasets[meta.index].trendOf !== undefined) continue
        let nearest = -1, distance = Infinity, first = Infinity, last = -Infinity
        meta.data.forEach((element, index) => {
            if (element.skip) return
            const x = element.getProps ? element.getProps(['x'], useFinalPosition).x : element.x
            if (!Number.isFinite(x)) return
            first = Math.min(first, x)
            last = Math.max(last, x)
            if (Math.abs(x - e.x) < distance) {
                distance = Math.abs(x - e.x)
                nearest = index
            }
        })
        if (nearest >= 0 && e.x >= first - SLICE_REACH && e.x <= last + SLICE_REACH) {
            items.push({ element: meta.data[nearest], datasetIndex: meta.index, index: nearest })
        }
    }
    return items
}

export { Chart }
