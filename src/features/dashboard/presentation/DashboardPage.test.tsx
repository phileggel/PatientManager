import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { fetchDashboardData } from "../api/dashboardService";
import DashboardPage from "./DashboardPage";

vi.mock("../api/dashboardService", () => ({ fetchDashboardData: vi.fn() }));

describe("DashboardPage", () => {
  it("#910: announces that the dashboard could not be read", async () => {
    vi.mocked(fetchDashboardData).mockResolvedValue({ success: false, error: "DatabaseError" });
    render(<DashboardPage />);

    expect(await screen.findByRole("alert")).toHaveTextContent("Failed to load dashboard data");
  });
});
