-- The worker that ran each finished encode, so the estimate groups throughput by worker scope.
ALTER TABLE "optimize_encodes" ADD COLUMN "workerId" text;
