package dev.andromeda.smoke;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.util.Log;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static final String TAG = "AndromedaSmoke";
    private int tapCount = 0;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Log.i(TAG, "MainActivity onCreate");

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setBackgroundColor(Color.parseColor("#111827"));

        TextView status = new TextView(this);
        status.setText("Andromeda Smoke Ready");
        status.setTextColor(Color.WHITE);
        status.setTextSize(22f);
        status.setGravity(Gravity.CENTER);
        status.setPadding(24, 24, 24, 36);

        Button button = new Button(this);
        button.setText("Tap Andromeda Smoke");
        button.setTextSize(18f);
        button.setOnClickListener(v -> {
            tapCount++;
            String msg = "Tapped x" + tapCount;
            status.setText(msg);
            Log.i(TAG, "Button clicked: " + msg);
        });

        root.addView(status);
        root.addView(button);
        setContentView(root);
    }
}

