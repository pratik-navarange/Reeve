package com.reeve.app

import android.app.*
import android.content.*
import android.graphics.Bitmap
import android.graphics.Canvas
import java.util.Calendar

object Reminder {
    private fun pi(ctx: Context) = PendingIntent.getBroadcast(
        ctx, 1, Intent(ctx, ReminderReceiver::class.java), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)

    fun schedule(ctx: Context, minuteOfDay: Int) {
        val c = Calendar.getInstance().apply {
            set(Calendar.HOUR_OF_DAY, minuteOfDay / 60); set(Calendar.MINUTE, minuteOfDay % 60)
            set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
            if (timeInMillis <= System.currentTimeMillis()) add(Calendar.DAY_OF_YEAR, 1)
        }
        ctx.getSystemService(AlarmManager::class.java).setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, c.timeInMillis, pi(ctx))
    }
    fun show(ctx: Context, force: Boolean) {
        val p = ctx.getSharedPreferences("reeve", 0)
        val daily = p.getBoolean("remind_on", true) || force; val pend = p.getBoolean("pend_on", false)
        if (!daily && !pend) return
        val lines = mutableListOf<String>()
        if (pend) {
            val r = p.getLong("recv", 0); val o = p.getLong("owe", 0)
            if (r > 0) lines.add("${rupees(r)} to receive")
            if (o > 0) lines.add("${rupees(o)} to pay")
        }
        val title = if (daily) "Time to log today's spending" else "Pending returns"
        val body = if (lines.isNotEmpty()) lines.joinToString("  ·  ") else "Add today's expenses in a few seconds."
        val nm = ctx.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel("reeve", "Reminders", NotificationManager.IMPORTANCE_DEFAULT))
        val open = PendingIntent.getActivity(ctx, 0, Intent(ctx, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val add = PendingIntent.getActivity(ctx, 1, Intent(ctx, MainActivity::class.java).putExtra("new", true), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val b = Notification.Builder(ctx, "reeve")
            .setSmallIcon(R.drawable.ic_stat_reeve).setColor(0xFF0F9D6B.toInt())
            .setContentTitle(title).setContentText(body).setStyle(Notification.BigTextStyle().bigText(body))
            .setShowWhen(false).setContentIntent(open).setAutoCancel(true)
        try { b.addAction(Notification.Action.Builder(android.graphics.drawable.Icon.createWithResource(ctx, R.drawable.ic_stat_reeve), "Add entry", add).build()) } catch (_: Throwable) {}
        try {
            val d = ctx.getDrawable(R.drawable.ic_launcher_foreground)
            if (d != null) {
                val bmp = Bitmap.createBitmap(256, 256, Bitmap.Config.ARGB_8888); val c = Canvas(bmp)
                val p = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG); p.color = 0xFFEEF3F0.toInt()
                c.drawRoundRect(0f, 0f, 256f, 256f, 59f, 59f, p)
                d.setBounds(-58, -58, 314, 314); d.draw(c); b.setLargeIcon(bmp)
                b.setSmallIcon(android.graphics.drawable.Icon.createWithBitmap(Bitmap.createScaledBitmap(bmp, 96, 96, true)))
            }
        } catch (_: Throwable) {}
        nm.notify(1, b.build())
    }

    fun cancel(ctx: Context) = ctx.getSystemService(AlarmManager::class.java).cancel(pi(ctx))

    /** paise -> "₹1,22,000" */
    fun rupees(p: Long): String {
        val s = (p / 100).toString()
        if (s.length <= 3) return "₹$s"
        var rest = s.dropLast(3); val parts = mutableListOf<String>()
        while (rest.length > 2) { parts.add(0, rest.takeLast(2)); rest = rest.dropLast(2) }
        if (rest.isNotEmpty()) parts.add(0, rest)
        return "₹" + parts.joinToString(",") + "," + s.takeLast(3)
    }
}

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, i: Intent) {
        val p = ctx.getSharedPreferences("reeve", 0)
        // Pehle agla alarm lagao: notification mein kuch bhi ho, reminder band nahi hoga.
        try { if (p.getBoolean("remind_on", true) || p.getBoolean("pend_on", false)) Reminder.schedule(ctx, p.getInt("remind_min", 21 * 60)) } catch (_: Throwable) {}
        try { Reminder.show(ctx, false) } catch (_: Throwable) {}
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, i: Intent) {
        val p = ctx.getSharedPreferences("reeve", 0)
        if (p.getBoolean("remind_on", true) || p.getBoolean("pend_on", false)) Reminder.schedule(ctx, p.getInt("remind_min", 21 * 60))
    }
}
