local function find_variable(calc, name)
  for _, variable in ipairs(calc:variables()) do
    if variable.name == name then
      return variable
    end
  end
end

describe("home screen", function()
  before_each(function(calc)
    calc:press("clear")
  end)

  test("reads the screen as text", function(calc)
    calc:type("2+2\n")
    calc:run{until_stable = true}
    local lines = calc:screen_text()
    expect(lines[#lines]):to_be("4")
  end)

  test("adds two numbers", function(calc)
    calc:type("2+2\n")
    expect_variable(calc, "Ans"):to_be(4)
  end)

  test("stores a real variable", function(calc)
    calc:press("5", "sto", "alpha", "math", "enter")
    expect_variable(calc, "A"):to_be(5)
    local variable = find_variable(calc, "A")
    expect(variable.type):to_be("real")
    expect(variable.archived):to_be(false)
    expect(variable.value):to_be_near(5, 1e-12)
  end)

  test("draws the expected screen", function(calc)
    calc:type("2+2\n")
    calc:run{until_stable = true}
    expect(calc:screen_hash()):to_be("41E9F217C7D2EAAC")
    expect_screen(calc):to_match("home_screen_2_plus_2.png")
  end)

  test("snapshots restore the exact machine", function(calc)
    local saved = calc:snapshot()
    local before = calc:screen_hash()
    calc:type("123\n")
    expect(calc:screen_hash() ~= before):to_be_truthy()
    calc:restore(saved)
    expect(calc:screen_hash()):to_be(before)
  end)
end)

describe("debugger", function()
  test("a write watchpoint stops on the store to A", function(calc)
    calc:type("5→A\n")
    local address = find_variable(calc, "A").address
    local id = calc:breakpoint{address = address, end_address = address + 8, write = true}
    calc:type("7→A")
    calc:key("enter", true)
    local stop = calc:run{frames = 60}
    calc:key("enter", false)
    expect(stop.reason):to_be("watchpoint")
    expect(stop.id):to_be(id)
    expect(stop.address >= address and stop.address <= address + 8):to_be_truthy()
    expect(calc:registers().pc):to_be(stop.pc)
  end)

  test("a conditional watchpoint waits for the right value", function(calc)
    calc:type("5→A\n")
    local address = find_variable(calc, "A").address
    calc:breakpoint{address = address + 2, write = true, condition = "value == $70"}
    calc:type("3→A\n")
    expect(calc:run{frames = 30}.reason):to_be("limit")
    calc:type("7→A")
    calc:key("enter", true)
    local stop = calc:run{frames = 60}
    calc:key("enter", false)
    expect(stop.reason):to_be("watchpoint")
    expect(stop.value):to_be(0x70)
  end)

  test("logpoints record values without stopping", function(calc)
    local idle = calc:registers().pc
    calc:breakpoint{address = idle, log = "pc={pc:x} hit {hits}"}
    expect(calc:run{frames = 30}.reason):to_be("limit")
    local log = calc:log()
    expect(#log > 0):to_be_truthy()
    expect(log[1].text):to_be(string.format("pc=%X hit 1", idle))
    expect(#calc:log()):to_be(0)
  end)

  test("run until stops when an expression turns true", function(calc)
    local target = calc:evaluate("frames") + 10
    local stop = calc:run{stop_when = "frames >= " .. target}
    expect(stop.reason):to_be("condition")
    expect(calc:evaluate("frames")):to_be(target)
    expect(calc:evaluate("1 + 2 * 3 == 7 && !f.z == !f.z")):to_be(1)
  end)
end)
