local SOURCE = [[
Disp "HELLO"
6*7→B
]]

setup(function(calc)
  calc:send_program("HELLO", SOURCE)
end)

test("the program arrives over the link", function(calc)
  local names = {}
  for _, variable in ipairs(calc:variables()) do
    names[#names + 1] = variable.name
  end
  expect(names):to_contain("HELLO")
end)

test("the program runs and stores its result", function(calc)
  calc:launch("HELLO")
  local result = calc:run{until_stable = true}
  expect(result.stable):to_be(true)
  expect_variable(calc, "B"):to_be(42)
  expect_screen(calc):to_match("basic_program_done.png")
end)

test("a source breakpoint stops before its line runs", function(calc)
  calc:basic_breakpoint("HELLO", 2)
  calc:launch("HELLO")
  local stop = calc:run{ms = 5000}
  expect(stop.reason):to_be("basic_breakpoint")
  expect(stop.line):to_be(2)
  calc:basic_breakpoint("HELLO", 2, false)
  calc:run{until_stable = true}
  expect_variable(calc, "B"):to_be(42)
end)

test("launching right after plugging in a USB device runs the program", function(calc)
  calc:usb_attach("ethernet")
  calc:launch("HELLO")
  calc:run{until_stable = true}
  expect_variable(calc, "B"):to_be(42)
end)
