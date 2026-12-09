package com.crux.example.weather.core

import android.util.Log
import com.crux.example.weather.crux_time.ClearTimer
import com.crux.example.weather.crux_time.NotifyAfter
import com.crux.example.weather.crux_time.TimerId
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import javax.inject.Inject
import javax.inject.Singleton
import kotlin.coroutines.coroutineContext

@Singleton
class TimeHandler
    @Inject
    constructor() {
        private val activeTimers = mutableMapOf<ULong, Job>()

        /// `NotifyAfter` is answered exactly once, with the id of the timer that
        /// fired.
        ///
        /// If `ClearTimer` arrives first the coroutine that is dispatching this
        /// request is cancelled, so it never gets as far as answering. Answering
        /// late would be harmless anyway — the core stops listening for this
        /// request the moment it clears the timer, and ignores any answer that
        /// arrives afterwards.
        suspend fun notifyAfter(operation: NotifyAfter): TimerId {
            val timerId = operation.id.value
            val delayMs = (operation.duration.nanos / 1_000_000u).toLong()
            Log.d(TAG, "notifyAfter: $delayMs ms (id=$timerId)")

            activeTimers[timerId] = checkNotNull(coroutineContext[Job]) { "no job to cancel" }
            try {
                delay(delayMs)
            } finally {
                activeTimers.remove(timerId)
            }

            Log.d(TAG, "timer elapsed (id=$timerId)")
            return operation.id
        }

        /// `ClearTimer` is a request: drop the timer and answer with the id it named.
        suspend fun clear(operation: ClearTimer): TimerId {
            val timerId = operation.id.value
            Log.d(TAG, "clear (id=$timerId)")
            activeTimers.remove(timerId)?.cancel()

            return operation.id
        }

        companion object {
            private const val TAG = "TimeHandler"
        }
    }
