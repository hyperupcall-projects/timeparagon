package dev.kofler.timeparagon.widget

import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.text.TextPaint
import android.text.TextUtils
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

/** Keep in sync with `day_widget_hour_height` in day_widget.xml. */
const val HOUR_HEIGHT_DP = 60f

/** Keep in sync with `day_widget_all_day_height` in day_widget.xml. */
const val ALL_DAY_ROW_DP = 30f

private const val GUTTER_DP = 34f
private const val END_PADDING_DP = 8f
/** The space between items side by side. Above and below they meet, as in the app. */
private const val COLUMN_GAP_DP = 2f
private const val RADIUS_DP = 6f

/** An item's edge, as `EVENT_EDGE` in `timeparagon_core::theme`, so back-to-back
 * items of one color still read as two. It straddles the outline. */
private const val EDGE_DP = 1f
private const val EDGE_COLOR = 0x47000000

/** A trip's edge, as `TRAVEL_EDGE` in `timeparagon_core::theme`. */
private const val TRAVEL_EDGE_DP = 0.75f
private const val TRAVEL_EDGE_COLOR = 0x73000000

/** The shortest a travel box is drawn, so its words fit in it. */
private const val TRAVEL_MIN_DP = 16f

/** Below this a column cannot show a useful word, so the rest collapse into "+N". */
private const val MIN_COLUMN_DP = 58f

/** An item's icons, as in `timeparagon_core::marks`: their side, the space
 * between two, below them, and kept above them clear of the text. */
private const val MARK_DP = 12f
private const val MARK_GAP_DP = 3f
private const val MARK_BOTTOM_DP = 4f
private const val MARK_CLEARANCE_DP = 1f

/** The units the icons' paths are drawn in, and their strokes' width in them. */
private const val MARK_GRID = 24f
private const val MARK_STROKE = 2f

/**
 * Reads path data written with absolute M, L, Q, C and Z, which is all
 * `timeparagon_core::marks` writes. Anything else is skipped.
 */
internal fun parsePath(data: String): Path {
    val path = Path()
    val tokens = data.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
    var index = 0
    while (index < tokens.size) {
        val token = tokens[index++]
        val n = mutableListOf<Float>()
        token.substring(1).toFloatOrNull()?.let { n += it }
        while (index < tokens.size) {
            n += tokens[index].toFloatOrNull() ?: break
            index++
        }
        when {
            token[0] == 'M' && n.size == 2 -> path.moveTo(n[0], n[1])
            token[0] == 'L' && n.size == 2 -> path.lineTo(n[0], n[1])
            token[0] == 'Q' && n.size == 4 -> path.quadTo(n[0], n[1], n[2], n[3])
            token[0] == 'C' && n.size == 6 -> path.cubicTo(n[0], n[1], n[2], n[3], n[4], n[5])
            token[0] == 'Z' && n.isEmpty() -> path.close()
        }
    }
    return path
}

/**
 * Which corners of a box meet another box directly above or below it. Those
 * are drawn square, so back-to-back items, or an item, the trip to the next
 * and the next, read as one continuous strip, as on the app's grids.
 */
internal class Corners(
    val topLeft: Boolean = false,
    val topRight: Boolean = false,
    val bottomRight: Boolean = false,
    val bottomLeft: Boolean = false,
) {
    /** Each corner's radius, as `Path.addRoundRect` takes them. */
    fun radii(radius: Float): FloatArray {
        val corner = { joined: Boolean -> if (joined) 0f else radius }
        val topLeft = corner(topLeft)
        val topRight = corner(topRight)
        val bottomRight = corner(bottomRight)
        val bottomLeft = corner(bottomLeft)
        return floatArrayOf(
            topLeft, topLeft, topRight, topRight,
            bottomRight, bottomRight, bottomLeft, bottomLeft,
        )
    }
}

/**
 * Finds the corners where boxes touch, as `timeparagon_core::calendar::layout`'s
 * `joined_corners` does for the app: one ends where the other starts, and the
 * other reaches under (or over) that corner. Boxes that overlap, like a trip
 * drawn over the end of the item before it, are not joined. Each box is its
 * left, top, right and bottom; edges within [tolerance] of each other meet.
 */
internal fun joinedCorners(boxes: List<FloatArray>, tolerance: Float): List<Corners> {
    val same = { a: Float, b: Float -> kotlin.math.abs(a - b) <= tolerance }
    val atOrBefore = { a: Float, b: Float -> a <= b + tolerance }
    val before = { a: Float, b: Float -> a < b - tolerance }
    // Whether `other` covers `x`, counting its left edge but not its right
    // one, or its right edge but not its left one.
    val coversLeft = { other: FloatArray, x: Float -> atOrBefore(other[0], x) && before(x, other[2]) }
    val coversRight = { other: FloatArray, x: Float -> before(other[0], x) && atOrBefore(x, other[2]) }
    return boxes.mapIndexed { index, box ->
        if (box[3] <= box[1]) return@mapIndexed Corners()
        var topLeft = false
        var topRight = false
        var bottomRight = false
        var bottomLeft = false
        boxes.forEachIndexed { otherIndex, other ->
            if (otherIndex == index || other[3] <= other[1]) return@forEachIndexed
            if (same(other[3], box[1])) {
                topLeft = topLeft || coversLeft(other, box[0])
                topRight = topRight || coversRight(other, box[2])
            }
            if (same(other[1], box[3])) {
                bottomLeft = bottomLeft || coversLeft(other, box[0])
                bottomRight = bottomRight || coversRight(other, box[2])
            }
        }
        Corners(topLeft, topRight, bottomRight, bottomLeft)
    }
}

class WidgetColors(
    val surface: Int,
    val text: Int,
    val muted: Int,
    val line: Int,
    val now: Int,
    val accent: Int,
    val onAccent: Int,
    val overflow: Int,
) {
    companion object {
        fun of(context: Context, preference: String): WidgetColors {
            val night = context.resources.configuration.uiMode and
                Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
            // The high contrast choices share these prefixes.
            val dark = when {
                preference.startsWith("light") -> false
                preference.startsWith("dark") -> true
                else -> night
            }
            return if (dark) {
                WidgetColors(
                    surface = 0xFF15171E.toInt(),
                    text = 0xFFE8EAF0.toInt(),
                    muted = 0xFF8D93A3.toInt(),
                    line = 0xFF2A2D37.toInt(),
                    now = 0xFFFF5A52.toInt(),
                    accent = 0xFF7C9CF5.toInt(),
                    onAccent = 0xFF10131A.toInt(),
                    overflow = 0xFF343845.toInt(),
                )
            } else {
                WidgetColors(
                    surface = 0xFFFCFCFD.toInt(),
                    text = 0xFF22252D.toInt(),
                    muted = 0xFF6F7583.toInt(),
                    line = 0xFFE8E9ED.toInt(),
                    now = 0xFFE5392F.toInt(),
                    accent = 0xFF4F7BEF.toInt(),
                    onAccent = 0xFFFFFFFF.toInt(),
                    overflow = 0xFFE2E4EA.toInt(),
                )
            }
        }
    }
}

/**
 * Draws the day. A widget's list can only hold whole views of a fixed set of
 * types, with no way to place one at a time of day, so the timeline is drawn as
 * one tall picture and handed to the list an hour at a time. Each row only
 * differs in where the canvas is translated, which keeps the seams invisible.
 */
class DayRenderer(
    private val data: WidgetDay,
    private val colors: WidgetColors,
    private val widthPx: Int,
    private val density: Float,
    private val fontScale: Float,
) {
    private val hourHeight = HOUR_HEIGHT_DP * density
    private val gutter = dp(GUTTER_DP)
    private val laneStart = gutter + dp(4f)
    private val laneWidth = widthPx - laneStart - dp(END_PADDING_DP)
    private val maxColumns = max(1, floor(laneWidth / dp(MIN_COLUMN_DP)).toInt())
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val text = TextPaint(Paint.ANTI_ALIAS_FLAG)
    private val markStroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val markPaths: Map<String, Path> = data.markPaths.mapValues { parsePath(it.value) }
    private val bold = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    private val regular = Typeface.create("sans-serif", Typeface.NORMAL)

    private fun dp(value: Float) = value * density
    private fun sp(value: Float) = value * density * fontScale

    /** The chips, wrapped into rows that fit the width. */
    val allDayRows: List<List<AllDayEvent>> = run {
        val rows = mutableListOf<MutableList<AllDayEvent>>()
        var used = Float.MAX_VALUE
        val available = widthPx - dp(16f)
        data.allDay.forEach { chip ->
            val width = chipWidth(chip, available)
            if (used + width + dp(4f) > available) {
                rows += mutableListOf<AllDayEvent>()
                used = 0f
            }
            rows.last() += chip
            used += width + dp(4f)
        }
        rows
    }

    private fun chipWidth(chip: AllDayEvent, available: Float): Float {
        text.typeface = regular
        text.textSize = sp(12f)
        return min(text.measureText(chip.title) + dp(16f), available)
    }

    fun drawAllDayRow(row: List<AllDayEvent>): Bitmap {
        val height = (ALL_DAY_ROW_DP * density).toInt()
        val bitmap = Bitmap.createBitmap(widthPx, height, Bitmap.Config.RGB_565)
        val canvas = Canvas(bitmap)
        canvas.drawColor(colors.surface)
        val available = widthPx - dp(16f)
        var x = dp(8f)
        row.forEach { chip ->
            val width = chipWidth(chip, available)
            val box = RectF(x, dp(3f), x + width, height - dp(3f))
            fill.color = chip.color
            canvas.drawRoundRect(box, dp(RADIUS_DP), dp(RADIUS_DP), fill)
            val textStart = x + dp(8f)
            drawLine(canvas, chip.title, textStart, box.centerY(), box.right - dp(8f) - textStart, inkOn(chip.color), 12f, regular)
            x += width + dp(4f)
        }
        return bitmap
    }

    fun drawHour(hour: Int): Bitmap {
        val top = (hour * hourHeight)
        val height = hourHeight.toInt()
        val bitmap = Bitmap.createBitmap(widthPx, height, Bitmap.Config.RGB_565)
        val canvas = Canvas(bitmap)
        canvas.drawColor(colors.surface)
        canvas.translate(0f, -top)

        val rowTop = top
        val rowBottom = top + height
        drawGrid(canvas, hour)
        // The next hour's label straddles the seam, so half of it lands here.
        drawGrid(canvas, hour + 1)

        // Edges straddle a box's outline, so one ending on the seam reaches past it.
        val reach = dp(EDGE_DP)
        val inRow = { box: RectF -> box.bottom + reach > rowTop && box.top - reach < rowBottom }
        val placed = placement
        placed.visible.forEach { place -> if (inRow(place.box)) drawItem(canvas, place) }
        placed.overflow.forEach { group -> if (inRow(group.box)) drawOverflow(canvas, group) }
        // Over the items, since a trip can run back across the one before it.
        placed.trips.forEach { trip -> if (inRow(trip.box)) drawTravel(canvas, trip) }
        data.nowMinutes()?.let { minutes ->
            val y = minutes * hourHeight / 60f
            if (y + dp(5f) > rowTop && y - dp(5f) < rowBottom) drawNow(canvas, y)
        }
        return bitmap
    }

    /** The hour worth showing right now: the current one, or 8am on another day. */
    fun scrollHour(): Int =
        max(0, (data.nowMinutes() ?: (8 * 60 - data.dayStartMinutes)) / 60)

    private fun drawGrid(canvas: Canvas, hour: Int) {
        val y = hour * hourHeight
        stroke.color = colors.line
        stroke.strokeWidth = max(1f, dp(0.75f))
        canvas.drawLine(laneStart - dp(2f), y, widthPx.toFloat(), y, stroke)
        val label = data.hours.getOrNull(hour) ?: return
        text.typeface = regular
        text.textSize = sp(11f)
        text.color = colors.muted
        text.textAlign = Paint.Align.RIGHT
        // The first label would be cut by the top of the list.
        val baseline = if (hour == 0) y + text.textSize + dp(1f) else y + text.textSize * 0.36f
        canvas.drawText(label, gutter - dp(2f), baseline, text)
        text.textAlign = Paint.Align.LEFT
    }

    private fun drawNow(canvas: Canvas, y: Float) {
        stroke.color = colors.now
        stroke.strokeWidth = dp(1.5f)
        canvas.drawLine(laneStart, y, widthPx.toFloat(), y, stroke)
        fill.color = colors.now
        canvas.drawCircle(laneStart, y, dp(4f), fill)
    }

    /** Anything drawn as a box on the timeline, whose corners can join others'. */
    private abstract class Piece(val box: RectF) {
        var corners = Corners()
    }

    private class Place(val item: WidgetItem, box: RectF) : Piece(box)

    private class Overflow(box: RectF, val count: Int) : Piece(box)

    private class Trip(val travel: WidgetTravel, box: RectF) : Piece(box)

    private class Placed(
        val visible: List<Place>,
        val overflow: List<Overflow>,
        val trips: List<Trip>,
    )

    private val placement: Placed by lazy {
        val visible = mutableListOf<Place>()
        val hidden = mutableListOf<WidgetItem>()
        data.items.forEach { item ->
            val columns = min(item.columns, maxColumns)
            // With too many at once, the last column that fits holds the count.
            if (item.columns > maxColumns && item.column >= maxColumns - 1) {
                hidden += item
            } else {
                visible += Place(item, boxFor(item.start, item.end, item.column, columns))
            }
        }

        val overflow = mutableListOf<Overflow>()
        var start = 0
        var end = 0
        var count = 0
        hidden.sortedBy { it.start }.forEach { item ->
            if (count > 0 && item.start >= end) {
                overflow += Overflow(boxFor(start, end, maxColumns - 1, maxColumns), count)
                count = 0
            }
            if (count == 0) {
                start = item.start
                end = item.end
            }
            end = max(end, item.end)
            count++
        }
        if (count > 0) overflow += Overflow(boxFor(start, end, maxColumns - 1, maxColumns), count)
        // A trip to an item folded into "+N" has nothing on screen to hang off.
        val trips = visible.mapNotNull { place -> place.item.travel?.let { tripFor(it, place.box) } }
        val pieces = visible + overflow + trips
        // Both sides of a seam come from the same minute, so they meet exactly
        // but for rounding; a minute apart is a whole dp.
        val joined = joinedCorners(
            pieces.map { floatArrayOf(it.box.left, it.box.top, it.box.right, it.box.bottom) },
            tolerance = dp(0.25f),
        )
        pieces.zip(joined).forEach { (piece, corners) -> piece.corners = corners }
        Placed(visible, overflow, trips)
    }

    /** Ends where the item starts and lasts as long as the trip takes. */
    private fun tripFor(travel: WidgetTravel, item: RectF): Trip {
        val height = max(travel.minutes * hourHeight / 60f, dp(TRAVEL_MIN_DP))
        val top = max(0f, item.top - height)
        val width = if (travel.halfWidth) item.width() / 2 else item.width()
        return Trip(travel, RectF(item.left, top, item.left + width, top + height))
    }

    /** Spans its minutes exactly, so one ending as the next starts meets it. */
    private fun boxFor(start: Int, end: Int, column: Int, columns: Int): RectF {
        val width = laneWidth / columns
        val left = laneStart + column * width
        val gap = dp(COLUMN_GAP_DP)
        return RectF(
            left + gap / 2,
            start * hourHeight / 60f,
            left + width - gap / 2,
            end * hourHeight / 60f,
        )
    }

    /** Fills a piece, square where it joins another, and draws its edge. */
    private fun drawPiece(canvas: Canvas, piece: Piece, color: Int, edge: Int, edgeWidth: Float) {
        val outline = Path()
        outline.addRoundRect(piece.box, piece.corners.radii(dp(RADIUS_DP)), Path.Direction.CW)
        fill.color = color
        canvas.drawPath(outline, fill)
        stroke.color = edge
        stroke.strokeWidth = edgeWidth
        canvas.drawPath(outline, stroke)
    }

    private fun drawItem(canvas: Canvas, place: Place) {
        val item = place.item
        val ink = inkOn(item.color)
        drawPiece(canvas, place, item.color, EDGE_COLOR, dp(EDGE_DP))

        canvas.save()
        canvas.clipRect(place.box)
        val left = place.box.left + dp(6f)
        val textWidth = place.box.right - dp(4f) - left
        var textBottom =
            drawLine(canvas, item.title, left, place.box.top + dp(14f), textWidth, ink, 13f, bold)
        if (place.box.height() >= dp(42f) && item.time.isNotEmpty()) {
            textBottom =
                drawLine(canvas, item.time, left, place.box.top + dp(31f), textWidth, ink, 11f, regular)
        }
        drawMarks(canvas, item, place.box, left, textBottom, ink)
        canvas.restore()
    }

    /**
     * The item's icons in its bottom-left corner, as on the app's grids: left
     * out where they would crowd the text above or reach past its right edge.
     */
    private fun drawMarks(
        canvas: Canvas,
        item: WidgetItem,
        box: RectF,
        left: Float,
        textBottom: Float,
        ink: Int,
    ) {
        val size = dp(MARK_DP)
        val top = box.bottom - dp(MARK_BOTTOM_DP) - size
        if (top < textBottom + dp(MARK_CLEARANCE_DP) || top < box.top) return
        markStroke.color = ink
        markStroke.alpha = (Color.alpha(ink) * 0.85f).toInt()
        markStroke.strokeWidth = max(1f, MARK_STROKE * size / MARK_GRID)
        val matrix = Matrix()
        var x = left
        for (name in item.marks) {
            val outline = markPaths[name] ?: continue
            if (x + size > box.right - dp(4f)) break
            matrix.setScale(size / MARK_GRID, size / MARK_GRID)
            matrix.postTranslate(x, top)
            val placed = Path(outline)
            placed.transform(matrix)
            canvas.drawPath(placed, markStroke)
            x += size + dp(MARK_GAP_DP)
        }
    }

    private fun drawTravel(canvas: Canvas, trip: Trip) {
        drawPiece(canvas, trip, trip.travel.color, TRAVEL_EDGE_COLOR, max(1f, dp(TRAVEL_EDGE_DP)))

        canvas.save()
        canvas.clipRect(trip.box)
        val left = trip.box.left + dp(6f)
        drawLine(
            canvas,
            trip.travel.label,
            left,
            trip.box.top + dp(TRAVEL_MIN_DP) / 2,
            trip.box.right - dp(4f) - left,
            inkOn(trip.travel.color),
            11f,
            regular,
        )
        canvas.restore()
    }

    private fun drawOverflow(canvas: Canvas, group: Overflow) {
        drawPiece(canvas, group, colors.overflow, EDGE_COLOR, dp(EDGE_DP))
        text.typeface = bold
        text.textSize = sp(12f)
        text.color = colors.text
        text.textAlign = Paint.Align.CENTER
        canvas.drawText("+${group.count}", group.box.centerX(), group.box.top + dp(18f), text)
        text.textAlign = Paint.Align.LEFT
    }

    /** One ellipsized line, vertically centred on [centre]. Returns where it ends below. */
    private fun drawLine(
        canvas: Canvas,
        value: String,
        left: Float,
        centre: Float,
        width: Float,
        color: Int,
        size: Float,
        face: Typeface,
    ): Float {
        text.typeface = face
        text.textSize = sp(size)
        val metrics = text.fontMetrics
        val bottom = centre + (metrics.descent - metrics.ascent) / 2
        if (width <= 0f) return bottom
        text.color = color
        val line = TextUtils.ellipsize(value.replace('\n', ' '), text, width, TextUtils.TruncateAt.END)
        val baseline = centre - (metrics.ascent + metrics.descent) / 2
        canvas.drawText(line, 0, line.length, left, baseline, text)
        return bottom
    }

    private fun inkOn(color: Int): Int {
        val channel = { value: Int ->
            val c = value / 255.0
            if (c <= 0.03928) c / 12.92 else Math.pow((c + 0.055) / 1.055, 2.4)
        }
        val luminance = 0.2126 * channel(Color.red(color)) +
            0.7152 * channel(Color.green(color)) +
            0.0722 * channel(Color.blue(color))
        return if (luminance > 0.4) 0xFF1B1D23.toInt() else Color.WHITE
    }
}
