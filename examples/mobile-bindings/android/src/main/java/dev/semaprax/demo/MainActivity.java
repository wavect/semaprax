package dev.semaprax.demo;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;
import dev.semaprax.Semaprax;
import dev.semaprax.SemapraxFailure;

public final class MainActivity extends Activity {
    @Override
    public void onCreate(Bundle state) {
        super.onCreate(state);
        TextView message = new TextView(this);
        message.setGravity(android.view.Gravity.CENTER);
        message.setTextSize(24);
        message.setText("Binding check failed");
        setContentView(message);
        try {
            System.loadLibrary("semaprax");
            boolean rejected = false;
            try {
                Semaprax.INSTANCE.step(0L, 0L, 0L);
            } catch (Exception error) {
                if (error instanceof SemapraxFailure) {
                    SemapraxFailure failure = (SemapraxFailure) error;
                    rejected = failure.getDomain() == 1 && failure.getCode() == 1L;
                }
            }
            if (!rejected) return;
            long waiting = Semaprax.INSTANCE.step(0L, 0L, 2L);
            if (waiting != 9L || Semaprax.INSTANCE.step(waiting, 2L, 1L) != waiting) return;
            if (Semaprax.INSTANCE.step(waiting, 2L, 2L) != 10L) return;
            message.setText("Ticket 2 complete");
        } catch (Exception | LinkageError error) {
            message.setText("Binding check failed");
        }
    }
}
